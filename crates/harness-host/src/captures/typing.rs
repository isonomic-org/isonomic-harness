// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A dictation's typing: where its text is aimed (the focus read at start
//! and at stop), and the delivery the loop asks for. Text goes only to the
//! place that was read, only while the focus is still there, never into a
//! secure field or a protected app, and only while the typing grant
//! stands.

use super::{lock, typing_off, Senses};
use crate::exec::CatchUnwind;
use crate::host::{Inner, Slot};
use harness_core::capture::{DeliveryOutcome, Evidence, SpokenLevel, Style};
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::{outcome_of, CaptureInput, DeliveryReport, Input as LoopInput, Target};
use harness_policy::capture::needs;
use harness_preset::CaptureTarget;
use harness_senses::dictation::apps::is_protected;
use harness_senses::dictation::sink::{Focus, Inserted, SinkError, SinkResult, TextSink};
use harness_senses::dictation::{deliverable, fit, style_for, FitContext, Rules};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

/// How long a read of the focus may take.
pub(super) const FOCUS_READ_MS: u64 = 2_000;

/// What the host keeps of a dictation until its text is delivered: the
/// focus reads, in order, and what `fit` needs that the loop does not send.
#[derive(Clone, Debug, Default)]
pub(crate) struct Aim {
    reads: Vec<Option<Focus>>,
    styles: Vec<(String, Style)>,
    vocabulary: Vec<String>,
}

impl Aim {
    pub(super) fn new(styles: Vec<(String, Style)>, vocabulary: Vec<String>) -> Self {
        Aim {
            reads: Vec::new(),
            styles,
            vocabulary,
        }
    }
}

/// The refusal a focus already shows (rule 7.18.1, as far as a read
/// tells): a secure field, a protected app, no field.
pub(super) fn refusal(f: &Focus) -> Option<&'static str> {
    if f.secure {
        Some(errors::TYPING_SECURE_FIELD)
    } else if f.protected || is_protected(&f.app.id) {
        Some(errors::TYPING_PROTECTED_APP)
    } else if f.field.is_none() {
        Some(errors::TYPING_NO_FIELD)
    } else {
        None
    }
}

/// The loop's view of a focus read: never the text around the cursor.
pub(super) fn target_of(read: &SinkResult<Focus>, styles: &[(String, Style)]) -> Target {
    match read {
        Ok(f) => Target {
            app: Some(f.app.clone()),
            field: f.field.clone(),
            style: style_for(&f.app.id, styles),
            refuses: refusal(f),
        },
        Err(e) => Target {
            app: None,
            field: None,
            style: Style::Sentences,
            refuses: Some(e.code),
        },
    }
}

/// Read the focus, within its time.
pub(super) async fn read_focus(inner: &Inner, sink: Arc<dyn TextSink>) -> SinkResult<Focus> {
    let asked = CatchUnwind(Box::pin(async move { sink.focus().await }));
    match inner.within(FOCUS_READ_MS, asked).await {
        Some(Ok(read)) => read,
        Some(Err(_)) => Err(SinkError::new(errors::TYPING_FAILED, "Typing failed.")),
        None => Err(SinkError::new(
            errors::SENSES_UNAVAILABLE,
            "Typing did not answer.",
        )),
    }
}

/// A report of text that was not typed: the text as it was given.
pub(super) fn untyped(text: String, e: &SinkError, at: Option<&Focus>) -> DeliveryReport {
    DeliveryReport {
        outcome: outcome_of(e.code),
        app: at.map(|f| f.app.clone()),
        field: at.and_then(|f| f.field.clone()),
        method: e.method.clone(),
        chars: u32::try_from(e.chars).unwrap_or(u32::MAX),
        clipboard: None,
        text,
        error: Some(ErrorInfo::new(e.code, e.message.clone())),
        redelivery: false,
    }
}

fn typed(text: String, i: Inserted, at: &Focus) -> DeliveryReport {
    DeliveryReport {
        outcome: match i.confirmed {
            true => DeliveryOutcome::Inserted,
            false => DeliveryOutcome::Unconfirmed,
        },
        app: Some(i.app),
        field: at.field.clone(),
        method: Some(i.method),
        chars: u32::try_from(i.chars).unwrap_or(u32::MAX),
        clipboard: i.clipboard,
        text,
        error: None,
        redelivery: false,
    }
}

/// What `fit` needs to place a text.
pub(super) struct Place<'a> {
    pub style: Style,
    pub evidence: Evidence,
    pub vocabulary: &'a [String],
}

/// Fit `text` to `at` and insert it there; what became of it.
pub(super) async fn put(
    sink: Arc<dyn TextSink>,
    session: &SessionId,
    text: String,
    at: &Focus,
    place: Place<'_>,
) -> DeliveryReport {
    let rules = Rules {
        style: place.style.clone(),
        tone: None,
        evidence: place.evidence,
        spoken: SpokenLevel::Off,
        vocabulary: place.vocabulary,
        fillers: None,
        replacements: &[],
    };
    let ctx = FitContext {
        before: at.before,
        after: at.after,
        selection: at.selection,
    };
    let fitted = deliverable(&fit(&text, &ctx, &rules), &place.style);
    let (sink, id, put, focus) = (sink, session.clone(), fitted.clone(), at.clone());
    let typed_ = async move { sink.insert(&id, &put, &focus).await };
    match CatchUnwind(Box::pin(typed_)).await {
        Ok(Ok(i)) => typed(fitted, i, at),
        Ok(Err(e)) => untyped(text, &e, Some(at)),
        Err(_) => {
            let why = "Typing broke off. Some of the text may be there.";
            untyped(
                text,
                &SinkError::new(errors::TYPING_UNFINISHED, why),
                Some(at),
            )
        }
    }
}

impl Inner {
    /// The grants a dictation needs to type still stand: those of its
    /// capture as counted at its start, typing among them.
    pub(super) fn may_type(&self, slot: &Slot, capture: &CaptureId) -> bool {
        match self.capture_of(slot, capture) {
            Some(c) => self.may_go_on(slot, &c),
            None => needs(&[], true).all(|(kind, id)| super::granted(self, slot, &kind, id)),
        }
    }

    /// Keep a focus read and tell the loop where the text is aimed.
    pub(super) fn aimed(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: &CaptureId,
        read: SinkResult<Focus>,
    ) -> CaptureInput {
        let Some(senses) = self.senses.as_ref() else {
            let target = target_of(&read, &[]);
            let capture = capture.clone();
            return CaptureInput::Target { capture, target };
        };
        let mut aims = lock(&senses.aims);
        let aim = aims.entry((slot.id.clone(), capture.clone())).or_default();
        let target = target_of(&read, &aim.styles);
        aim.reads.push(read.ok());
        let capture = capture.clone();
        CaptureInput::Target { capture, target }
    }

    /// Read the focus at a dictation's stop, beside the stop itself.
    pub(super) fn aim_at_stop(self: &Arc<Self>, slot: &Arc<Slot>, capture: &CaptureId) {
        let sink = self.senses.as_ref().and_then(|s| s.sink.clone());
        let (me, slot, capture) = (self.clone(), slot.clone(), capture.clone());
        self.deps.spawner.spawn(Box::pin(async move {
            let read = match sink {
                Some(sink) => read_focus(&me, sink).await,
                None => Err(typing_off()),
            };
            let input = me.aimed(&slot, &capture, read);
            me.apply(&slot, LoopInput::Capture(input)).await;
        }));
    }

    /// Type a dictation's text where it is aimed, and tell the loop what
    /// became of it.
    pub(crate) fn deliver(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: CaptureId,
        generation: u32,
        (text, style, evidence): (String, Style, Evidence),
    ) {
        let (me, slot) = (self.clone(), slot.clone());
        self.deps.spawner.spawn(Box::pin(async move {
            let aim = me.take_aim(&slot, &capture);
            let at = typed_at(&aim.reads, &slot.cfg.preset.capture.target);
            let focus = match &at {
                Ok(f) => Some(*f),
                Err((_, f)) => *f,
            };
            let report = match (me.sink(), at) {
                (None, _) => untyped(text, &typing_off(), None),
                _ if !me.may_type(&slot, &capture) => {
                    let why = "A permission of the app was withdrawn.";
                    let e = SinkError::new(errors::CAPTURE_NOT_GRANTED, why);
                    untyped(text, &e, focus)
                }
                (Some(_), Err((e, at))) => untyped(text, &e, at),
                (Some(sink), Ok(at)) => {
                    let vocabulary = &aim.vocabulary;
                    let place = Place {
                        style,
                        evidence,
                        vocabulary,
                    };
                    put(sink, &slot.id, text, at, place).await
                }
            };
            if slot.failed.load(SeqCst) {
                return;
            }
            let input = CaptureInput::Delivered {
                capture,
                generation,
                report,
            };
            me.apply(&slot, LoopInput::Capture(input)).await;
        }));
    }

    /// Put a dictation's text on the clipboard, and tell the loop.
    pub(crate) fn copy(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: CaptureId,
        generation: u32,
        text: String,
    ) {
        let (me, slot) = (self.clone(), slot.clone());
        self.deps.spawner.spawn(Box::pin(async move {
            me.take_aim(&slot, &capture);
            let report = match me.sink() {
                None => untyped(text, &typing_off(), None),
                Some(sink) => {
                    let (id, put) = (slot.id.clone(), text.clone());
                    let copied = async move { sink.copy(&id, &put).await };
                    match CatchUnwind(Box::pin(copied)).await {
                        Ok(Ok(())) => DeliveryReport {
                            outcome: DeliveryOutcome::Copied,
                            app: None,
                            field: None,
                            method: None,
                            chars: u32::try_from(text.chars().count()).unwrap_or(u32::MAX),
                            clipboard: None,
                            text,
                            error: None,
                            redelivery: false,
                        },
                        Ok(Err(e)) => untyped(text, &failed_as(e), None),
                        Err(_) => untyped(text, &failed_as(copy_broke()), None),
                    }
                }
            };
            if slot.failed.load(SeqCst) {
                return;
            }
            let input = CaptureInput::Delivered {
                capture,
                generation,
                report,
            };
            me.apply(&slot, LoopInput::Capture(input)).await;
        }));
    }

    pub(super) fn sink(&self) -> Option<Arc<dyn TextSink>> {
        self.senses.as_ref().and_then(|s| s.sink.clone())
    }

    fn take_aim(&self, slot: &Slot, capture: &CaptureId) -> Aim {
        let senses: Option<&Arc<Senses>> = self.senses.as_ref();
        senses
            .and_then(|s| lock(&s.aims).remove(&(slot.id.clone(), capture.clone())))
            .unwrap_or_default()
    }
}

/// The read the preset names: the one at start, or the one at stop (the
/// last there is when the stop's read never came).
fn pick<'a>(reads: &'a [Option<Focus>], target: &CaptureTarget) -> Option<&'a Focus> {
    let read = match target {
        CaptureTarget::Start => reads.first(),
        CaptureTarget::Stop => reads.get(1).or(reads.last()),
    };
    read.and_then(Option::as_ref)
}

/// Where the text is typed: the read the preset names, judged again as
/// it is typed (rule 7.18.1). The loop may have judged another read, as
/// when the stop's read came after its wait.
fn typed_at<'a>(
    reads: &'a [Option<Focus>],
    target: &CaptureTarget,
) -> Result<&'a Focus, (SinkError, Option<&'a Focus>)> {
    let Some(at) = pick(reads, target) else {
        let e = SinkError::new(errors::TYPING_NO_FIELD, "No field takes text.");
        return Err((e, None));
    };
    match refusal(at) {
        Some(code) => {
            let e = SinkError::new(code, "The text was not typed there.");
            Err((e, Some(at)))
        }
        None => Ok(at),
    }
}

/// A copy that failed is outcome `failed`, whatever the sink said.
fn failed_as(e: SinkError) -> SinkError {
    SinkError {
        code: errors::TYPING_FAILED,
        ..e
    }
}

fn copy_broke() -> SinkError {
    SinkError::new(errors::TYPING_FAILED, "The clipboard could not be written.")
}

#[cfg(test)]
#[path = "typing_tests.rs"]
mod tests;
