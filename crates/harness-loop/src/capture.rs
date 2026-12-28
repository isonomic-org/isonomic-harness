// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures (`docs/captures.md`): a recording a person started, from its
//! start to the end of what is done with it. A capture belongs to no turn:
//! it runs beside one, and neither waits for the other.
//!
//! A capture is *listening*, then *draining* once it was stopped (what was
//! already said is still written down), then *ended*. A dictation goes on:
//! its text is cleaned up for the app the person was in when they stopped,
//! *finishing* while it is typed there, and done once the log says what
//! became of it.

use crate::machine::Session;
use crate::{Output, Refusal};
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_senses::dictate::{self, Style};
use harness_senses::transcript::{Assembler, Segment};
use harness_senses::{EndReason, Focus, Heard, Inserted, SenseError, SpeechRole};

mod delivered;
mod seal;
mod types;
mod watch;

use delivered::{interrupted, untyped};

pub use types::*;
pub use watch::limit_due;

/// A dictation stopped sooner than this after its start was a slip of the
/// finger: it is thrown away.
pub const TAP_MS: Millis = 300;
/// How long after its stop a capture may take to write down the rest: as
/// long as it listened, within these. Nothing it still hears extends that,
/// so a listener that missed the stop is let go too.
pub const DRAIN_WAIT_MS: std::ops::RangeInclusive<Millis> = 120_000..=1_200_000;
/// How long the answer to "where would text go" is waited for.
pub const FOCUS_WAIT_MS: Millis = 5_000;
/// How long typing may take before it counts as broken off.
pub const TYPING_WAIT_MS: Millis = 30_000;

#[derive(Debug, PartialEq)]
enum State {
    Listening,
    Draining,
    /// `capture.end` is written, at this time; the text waits to know
    /// where it goes.
    Ended(Millis),
    /// The text was handed over to be typed, at this time.
    Finishing(Millis, Handed),
}

/// What was handed over to be typed.
#[derive(Debug, PartialEq)]
struct Handed {
    app: AppRef,
    text: String,
    /// The typing has begun: from now on part of it may be there.
    typing: bool,
}

/// An open capture.
pub(crate) struct Capture {
    id: CaptureId,
    kind: CaptureKind,
    sources: Vec<CaptureSource>,
    language: Option<String>,
    started: Millis,
    max_ms: u64,
    state: State,
    /// Why it was stopped, and when.
    stopped: Option<(CaptureStop, Millis)>,
    assembler: Assembler,
    /// A dictation's segments, for its text.
    said: Vec<Segment>,
    segments: u32,
    speech_ms: u64,
    lost_ms: u64,
    focus: Option<Result<Focus, SenseError>>,
    /// A screen watch's pauses and glances.
    watch: Option<watch::Run>,
}

impl Capture {
    fn hears(&self) -> bool {
        matches!(self.state, State::Listening | State::Draining)
    }

    fn text(&self, style: Style) -> String {
        let heard_in = self.said.iter().find_map(|s| s.language.as_deref());
        let language = self.language.as_deref().or(heard_in).unwrap_or_default();
        dictate::polish(&dictate::join(&self.said), style, language)
    }
}

impl Session {
    /// The captures that listen, or whose text is not yet typed.
    pub fn captures(&self) -> Vec<CaptureInfo> {
        let info = |c: &Capture| CaptureInfo {
            session: self.id.clone(),
            capture: c.id.clone(),
            kind: c.kind.clone(),
            sources: c.sources.clone(),
            started_at: c.started,
            paused_until: c.watch.as_ref().and_then(|w| w.paused_until(self.now)),
            segments: c.segments,
            phase: match c.state {
                State::Listening => CapturePhase::Listening,
                State::Draining => CapturePhase::Transcribing,
                State::Ended(_) | State::Finishing(..) => CapturePhase::Inserting,
            },
        };
        self.captures.iter().map(info).collect()
    }

    pub(crate) fn capture(&mut self, input: CaptureInput) {
        let (id, input) = match input {
            CaptureInput::Start {
                spec,
                role,
                max_ms,
                by,
            } => return self.start_capture(spec, role, max_ms, by),
            CaptureInput::Interrupt => return self.end_captures(interrupted()),
            CaptureInput::Paused { capture, until } => return self.pause_watch(&capture, until),
            CaptureInput::Watched {
                capture,
                reason,
                glances,
                paused_ms,
                error,
            } => return self.watched(&capture, reason, (glances, paused_ms), error),
            CaptureInput::Heard { ref capture, .. }
            | CaptureInput::Stop { ref capture, .. }
            | CaptureInput::Revoked { ref capture }
            | CaptureInput::Focused { ref capture, .. }
            | CaptureInput::Typing { ref capture }
            | CaptureInput::Delivered { ref capture, .. } => (capture.clone(), input),
        };
        let Some(i) = self.captures.iter().position(|c| c.id == id) else {
            return self.out.push(Output::Refused(Refusal::NotOpen));
        };
        let hears = self.captures[i].hears();
        match input {
            CaptureInput::Heard { heard, .. } if hears => self.heard(i, heard),
            CaptureInput::Stop { discard, .. } if hears => self.stop_capture(i, discard),
            CaptureInput::Stop { discard: true, .. } if self.may_drop(i) => self.throw_away(i),
            CaptureInput::Revoked { .. } if hears => self.cut(i, CaptureStop::Revoked, None),
            CaptureInput::Focused { at, .. } if self.captures[i].focus.is_none() => {
                self.captures[i].focus = Some(at);
                if matches!(self.captures[i].state, State::Ended(_)) {
                    self.hand_over(i);
                }
            }
            CaptureInput::Typing { .. } => match &mut self.captures[i].state {
                State::Finishing(at, handed) if !handed.typing => {
                    *at = self.now;
                    handed.typing = true;
                }
                _ => self.out.push(Output::Refused(Refusal::NotOpen)),
            },
            CaptureInput::Delivered { result, .. }
                if matches!(self.captures[i].state, State::Finishing(..)) =>
            {
                self.delivered(i, result)
            }
            _ => self.out.push(Output::Refused(Refusal::NotOpen)),
        }
    }

    fn start_capture(&mut self, spec: CaptureSpec, role: SpeechRole, max_ms: u64, by: Decider) {
        let id = CaptureId::new(self.next_id("cap"));
        let watch = (spec.kind == CaptureKind::ScreenWatch).then(watch::Run::default);
        self.emit_apart(Event::CaptureStart(CaptureStart {
            capture: id.clone(),
            kind: spec.kind.clone(),
            sources: spec.sources.clone(),
            role: watch.is_none().then(|| role.as_str().to_owned()),
            language: spec.language.clone(),
            title: spec.title,
            by,
            slow: false,
            system_scope: None,
            system_path: None,
            scope_fallback: false,
            mic_mode: None,
            device: None,
            device_fallback: false,
            channel: None,
            vocabulary_cut: false,
        }));
        self.captures.push(Capture {
            id: id.clone(),
            kind: spec.kind,
            sources: spec.sources,
            language: spec.language,
            started: self.now,
            max_ms,
            state: State::Listening,
            stopped: None,
            assembler: Assembler::new(spec.vocabulary),
            said: Vec::new(),
            segments: 0,
            speech_ms: 0,
            lost_ms: 0,
            focus: None,
            watch,
        });
        self.phase(id, CapturePhase::Listening);
    }

    fn phase(&mut self, capture: CaptureId, phase: CapturePhase) {
        self.live(capture, None, |d| d.phase = Some(phase));
    }

    fn live(
        &mut self,
        capture: CaptureId,
        source: Option<CaptureSource>,
        set: impl FnOnce(&mut CaptureDelta),
    ) {
        let mut delta = CaptureDelta {
            session: self.id.clone(),
            capture,
            after_seq: self.seq,
            source,
            level: None,
            partial: None,
            phase: None,
        };
        set(&mut delta);
        self.out.push(Output::Capture(delta));
    }

    fn heard(&mut self, i: usize, heard: Heard) {
        let c = &mut self.captures[i];
        let id = c.id.clone();
        match heard {
            Heard::Level { source, level } => {
                self.live(id, Some(source.into()), |d| d.level = Some(level.min(100)));
            }
            Heard::Partial { source, text } => {
                self.live(id, Some(source.into()), |d| d.partial = Some(text));
            }
            Heard::Lost { ms, .. } => c.lost_ms = c.lost_ms.saturating_add(ms),
            Heard::Ready { .. }
            | Heard::Gap { .. }
            | Heard::Trouble { .. }
            | Heard::MicMode { .. }
            | Heard::Short { .. } => {}
            Heard::Final(segment) => {
                let Some(s) = c.assembler.take(segment) else {
                    return;
                };
                c.segments = s.n;
                c.speech_ms += s.end_ms - s.start_ms;
                let line = Transcript {
                    capture: id,
                    n: s.n,
                    source: s.source.into(),
                    start_ms: s.start_ms,
                    end_ms: s.end_ms,
                    text: s.text.clone(),
                    said: (s.said != s.text).then(|| s.said.clone()),
                    language: s.language.clone(),
                    forced: false,
                    speaker: None,
                };
                if c.kind == CaptureKind::Dictation {
                    c.said.push(s);
                }
                self.emit_apart(Event::Transcript(line));
            }
            Heard::Ended(EndReason::Cancelled) => {
                self.end(i, CaptureStop::Cancelled, None);
            }
            Heard::Ended(EndReason::Failed(e)) => {
                self.end(i, CaptureStop::Failed, Some(e.into()));
            }
            Heard::Ended(EndReason::Stopped) => {
                if c.stopped.is_none() {
                    // It stopped by itself: as if the person had.
                    self.drain(i, CaptureStop::Stopped);
                }
                let why = self.captures[i]
                    .stopped
                    .as_ref()
                    .map(|(why, _)| why.clone());
                self.end(i, why.unwrap_or(CaptureStop::Stopped), None);
            }
        }
    }

    fn stop_capture(&mut self, i: usize, discard: bool) {
        let c = &self.captures[i];
        let listening = c.state == State::Listening;
        let slip = listening
            && c.kind == CaptureKind::Dictation
            && self.now.saturating_sub(c.started) < TAP_MS;
        if discard || slip {
            self.cut(i, CaptureStop::Cancelled, None);
        } else if listening {
            self.drain(i, CaptureStop::Stopped);
        }
    }

    /// Listening is over, and its text is not being typed yet.
    fn may_drop(&self, i: usize) -> bool {
        match &self.captures[i].state {
            State::Ended(_) => true,
            State::Finishing(_, handed) => !handed.typing,
            _ => false,
        }
    }

    /// The person throws a text away before it is typed.
    fn throw_away(&mut self, i: usize) {
        let c = self.captures.remove(i);
        let app = match c.state {
            State::Finishing(_, handed) => Some(handed.app),
            _ => None,
        };
        self.emit_apart(Event::CaptureDelivered(CaptureDelivered {
            capture: c.id,
            app,
            method: None,
            chars: Some(0),
            outcome: DeliveryOutcome::Refused,
            polish: None,
            text: None,
            error: None,
        }));
    }

    /// Stop listening, and wait for the rest of what was said.
    fn drain(&mut self, i: usize, why: CaptureStop) {
        let now = self.now;
        let c = &mut self.captures[i];
        c.state = State::Draining;
        c.stopped = Some((why, now));
        let (id, focus) = (c.id.clone(), c.kind == CaptureKind::Dictation);
        self.out.push(Output::StopListening {
            capture: id.clone(),
            cancel: false,
            focus,
        });
        self.phase(id, CapturePhase::Transcribing);
    }

    /// End it now: nothing more is written down.
    fn cut(&mut self, i: usize, why: CaptureStop, error: Option<ErrorInfo>) {
        self.out.push(Output::StopListening {
            capture: self.captures[i].id.clone(),
            cancel: true,
            focus: false,
        });
        self.end(i, why, error);
    }

    /// Write `capture.end`, and go on with a dictation the person stopped.
    fn end(&mut self, i: usize, reason: CaptureStop, error: Option<ErrorInfo>) {
        let now = self.now;
        let c = &mut self.captures[i];
        let until = c.stopped.as_ref().map_or(now, |(_, at)| *at);
        let heard = c.assembler.dropped();
        let dropped = DroppedSegments {
            empty: heard.empty,
            stock: heard.stock,
            repeat: heard.repeat,
            looped: 0,
            echo: 0,
            short: 0,
        };
        let event = CaptureEnd {
            capture: c.id.clone(),
            reason: reason.clone(),
            duration_ms: until.saturating_sub(c.started),
            speech_ms: c.speech_ms,
            segments: c.segments,
            lost_ms: (c.lost_ms > 0).then_some(c.lost_ms),
            dropped: (dropped != DroppedSegments::default()).then_some(dropped),
            cut: (heard.cut > 0).then_some(heard.cut),
            glances: c.watch.as_ref().map(|w| w.glances),
            paused_ms: c.watch.as_ref().map(|w| w.paused_ms(now)),
            error,
            gap_ms: None,
            corrected: None,
            mic_modes: Vec::new(),
            mic_modes_more: false,
            languages: Vec::new(),
        };
        c.state = State::Ended(now);
        let types = c.kind == CaptureKind::Dictation
            && matches!(reason, CaptureStop::Stopped | CaptureStop::Limit);
        let ready = c.said.is_empty() || c.focus.is_some();
        self.emit_apart(Event::CaptureEnd(event));
        if !types {
            self.captures.remove(i);
        } else if ready {
            self.hand_over(i);
        }
    }

    /// Clean up a dictation's text and hand it over to be typed, or write
    /// down why it is not.
    fn hand_over(&mut self, i: usize) {
        let now = self.now;
        let c = &mut self.captures[i];
        let id = c.id.clone();
        let (app, error, text) = match c.focus.take() {
            Some(Ok(at)) => {
                let text = c.text(at.style);
                if !text.trim().is_empty() {
                    c.state = State::Finishing(
                        now,
                        Handed {
                            app: at.app.clone(),
                            text: text.clone(),
                            typing: false,
                        },
                    );
                    self.out.push(Output::Deliver {
                        capture: id.clone(),
                        text,
                        at,
                    });
                    return self.phase(id, CapturePhase::Inserting);
                }
                (Some(at.app), None, text)
            }
            Some(Err(e)) => (None, Some(e.into()), c.text(Style::Sentences)),
            None => (None, None, String::new()),
        };
        self.captures.remove(i);
        self.emit_apart(Event::CaptureDelivered(untyped(id, app, text, error)));
    }

    fn delivered(&mut self, i: usize, result: Result<Inserted, SenseError>) {
        let c = self.captures.remove(i);
        let State::Finishing(_, handed) = c.state else {
            return;
        };
        let event = match result {
            Ok(done) => CaptureDelivered {
                capture: c.id,
                app: Some(done.app),
                method: Some(done.method),
                chars: Some(done.chars as u64),
                outcome: DeliveryOutcome::Ok,
                polish: Some(Polish::Rules),
                text: Some(handed.text),
                error: None,
            },
            Err(e) => untyped(c.id, Some(handed.app), handed.text, Some(e.into())),
        };
        self.emit_apart(Event::CaptureDelivered(event));
    }

    /// The session takes no more input, or is put away: every capture ends
    /// here, with `error`.
    pub(crate) fn end_captures(&mut self, error: ErrorInfo) {
        while let Some(c) = self.captures.first() {
            if c.hears() {
                self.cut(0, CaptureStop::Failed, Some(error.clone()));
                continue;
            }
            let c = self.captures.remove(0);
            let (app, text, typing) = match c.state {
                State::Finishing(_, handed) => (Some(handed.app), handed.text, handed.typing),
                _ => (None, c.text(Style::Sentences), false),
            };
            let mut event = untyped(c.id, app, text, Some(error.clone()));
            if event.outcome != DeliveryOutcome::Empty {
                event.outcome = match typing {
                    true => DeliveryOutcome::Unknown,
                    false => DeliveryOutcome::Failed,
                };
                event.chars = (!typing).then_some(0);
            }
            self.emit_apart(Event::CaptureDelivered(event));
        }
    }

    /// The longest times.
    pub(crate) fn tick_captures(&mut self) {
        let now = self.now;
        let past = |since: Millis, wait: u64| now.saturating_sub(since) >= wait;
        // From the back: a capture that is over leaves the list.
        for i in (0..self.captures.len()).rev() {
            let c = &mut self.captures[i];
            match c.state {
                State::Listening if watch::over(c, now) => self.drain(i, CaptureStop::Limit),
                State::Draining => {
                    let stopped = c.stopped.as_ref().map_or(c.started, |(_, at)| *at);
                    let listened = stopped.saturating_sub(c.started);
                    let wait = listened.clamp(*DRAIN_WAIT_MS.start(), *DRAIN_WAIT_MS.end());
                    if past(stopped, wait) {
                        let why = "The rest of what was said was not written down in time.";
                        let error = ErrorInfo::new(errors::SPEECH_FAILED, why);
                        self.cut(i, CaptureStop::Failed, Some(error));
                    }
                }
                State::Ended(at) if past(at, FOCUS_WAIT_MS) => {
                    c.focus = Some(Err(SenseError::new(
                        errors::SENSES_UNAVAILABLE,
                        "Typing did not answer.",
                    )));
                    self.hand_over(i);
                }
                State::Finishing(at, ref handed) if past(at, TYPING_WAIT_MS) => {
                    let (code, why) = match handed.typing {
                        true => (
                            errors::TYPING_UNFINISHED,
                            "Typing did not answer. Some of the text may be there.",
                        ),
                        false => (errors::TYPING_FAILED, "Typing did not begin."),
                    };
                    self.delivered(i, Err(SenseError::new(code, why)));
                }
                _ => {}
            }
        }
    }
}
