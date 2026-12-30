// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A person's dictations once they ended: the history of them, the text
//! typed again at the current focus (paste last), the lock of a running
//! one, the removal of one's text, and a spoken message's text for the
//! composer. Nothing here runs without the person's act.

use super::typing::{put, read_focus, refusal, untyped, Place};
use super::{failed, refused, unknown};
use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::capture::*;
use harness_core::future::BoxFuture;
use harness_core::senses::errors;
use harness_core::*;
use harness_log::capture::{dictations, redaction, DictationRow};
use harness_loop::{CaptureInput, DeliveryReport, Input as LoopInput, Output};
use harness_senses::dictation::sink::SinkError;
use harness_senses::dictation::{draft_text, FitContext, Rules, ShapeInput};
use harness_senses::SenseError;
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The speech captures whose terms a session keeps.
const KEPT_TERMS: usize = 16;

/// Keep a speech capture's terms for its text after it ends.
pub(super) fn keep_terms(slot: &Slot, kind: &CaptureKind, capture: &CaptureId, terms: Vec<String>) {
    if !matches!(kind, CaptureKind::Dictation | CaptureKind::VoiceInput) {
        return;
    }
    let mut kept = lock(&slot.terms);
    if kept.len() == KEPT_TERMS {
        kept.pop_front();
    }
    kept.push_back((capture.clone(), terms));
}

/// The terms a speech capture was given; none when they are gone.
fn terms_of(slot: &Slot, capture: &CaptureId) -> Vec<String> {
    let kept = lock(&slot.terms);
    let found = kept.iter().find(|(c, _)| c == capture);
    found.map(|(_, t)| t.clone()).unwrap_or_default()
}

/// A page of dictations: 50 unless asked, 500 at most.
const PAGE: usize = 50;
const PAGE_MAX: usize = 500;

/// Which dictations to list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DictationFilter {
    /// Only these sessions; empty: every session the caller may see.
    pub sessions: Vec<SessionId>,
    /// Started at or after.
    pub since: Option<Millis>,
    /// Started before.
    pub until: Option<Millis>,
    /// Case-insensitive substring of the delivered text.
    pub text: Option<String>,
    /// The cursor of the last page.
    pub cursor: Option<String>,
    /// Default 50 when 0; at most 500.
    pub limit: usize,
}

/// One dictation in a listing.
#[derive(Clone, Debug, PartialEq)]
pub struct DictationEntry {
    /// Its session.
    pub session: SessionId,
    /// What the log shows of it.
    pub row: DictationRow,
}

fn refusal_of(code: &'static str, why: &str) -> HostError {
    failed(SenseError::new(code, why))
}

/// Where an entry stands in the listing: newest first.
fn key(e: &DictationEntry) -> (std::cmp::Reverse<Millis>, String, String) {
    let (s, c) = (
        e.session.as_str().to_owned(),
        e.row.capture.as_str().to_owned(),
    );
    (std::cmp::Reverse(e.row.started_at), s, c)
}

fn cursor_of(e: &DictationEntry) -> String {
    format!(
        "{}:{}:{}",
        e.row.started_at,
        e.session.as_str(),
        e.row.capture.as_str()
    )
}

fn parse_cursor(c: &str) -> Option<(std::cmp::Reverse<Millis>, String, String)> {
    let mut parts = c.splitn(3, ':');
    let at = parts.next()?.parse().ok()?;
    let (s, c) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    Some((std::cmp::Reverse(at), s, c))
}

/// The session's own events, from memory when it is loaded.
fn own(events: Vec<SessionEvent>, session: &SessionId) -> Vec<SessionEvent> {
    events
        .into_iter()
        .filter(|e| &e.session == session)
        .collect()
}

/// The capture's segment texts, in order of their start.
fn segments(events: &[SessionEvent], capture: &CaptureId) -> Vec<String> {
    let mut said: Vec<(u64, String)> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::Transcript(t) if t.capture == *capture => Some((t.start_ms, t.text.clone())),
            _ => None,
        })
        .collect();
    said.sort_by_key(|(at, _)| *at);
    said.into_iter().map(|(_, t)| t).collect()
}

/// The capture's start and end, as the log has them.
fn bounds<'a>(
    events: &'a [SessionEvent],
    capture: &CaptureId,
) -> (Option<&'a CaptureStart>, Option<&'a CaptureEnd>) {
    let start = events.iter().find_map(|e| match &e.event {
        Event::CaptureStart(s) if s.capture == *capture => Some(s),
        _ => None,
    });
    let end = events.iter().find_map(|e| match &e.event {
        Event::CaptureEnd(c) if c.capture == *capture => Some(c),
        _ => None,
    });
    (start, end)
}

impl Inner {
    async fn events_of(self: &Arc<Self>, meta: &harness_log::SessionMeta) -> Vec<SessionEvent> {
        let loaded = self.slot(&meta.id).map(|s| lock(&s.lp).events().to_vec());
        let events = match loaded {
            Some(events) => events,
            None => self.history(meta).await.unwrap_or_default(),
        };
        own(events, &meta.id)
    }

    /// The checks of rule 7.19.4 before the person's token: the text to
    /// type again, its style and its language.
    fn redeliverable(
        &self,
        slot: &Slot,
        capture: &CaptureId,
    ) -> Result<(String, Style, Evidence), HostError> {
        let events = own(lock(&slot.lp).events().to_vec(), &slot.id);
        let (start, end) = bounds(&events, capture);
        if !start.is_some_and(|s| s.kind == CaptureKind::Dictation) {
            return Err(unknown());
        }
        if self.senses.as_ref().is_some_and(|s| s.hearing()) {
            let why = "Another recording is running.";
            return Err(refusal_of(errors::CAPTURE_BUSY, why));
        }
        if self.capture_of(slot, capture).is_some() {
            let why = "This dictation is still being finished.";
            return Err(refusal_of(errors::CAPTURE_RUNNING, why));
        }
        let row = dictations(&events)
            .into_iter()
            .find(|r| r.capture == *capture);
        let row = row.ok_or_else(unknown)?;
        let gone = |r: &CaptureStop| {
            matches!(
                r,
                CaptureStop::Cancelled | CaptureStop::Revoked | CaptureStop::Failed
            )
        };
        let cancelled = row.redacted
            || end.is_some_and(|e| gone(&e.reason))
            || row
                .delivered
                .as_ref()
                .is_some_and(|d| d.outcome == DeliveryOutcome::Cancelled);
        if cancelled {
            let why = "This dictation was cancelled or removed.";
            return Err(refusal_of(errors::CAPTURE_CANCELLED, why));
        }
        let delivered = row.delivered.as_ref();
        let text = delivered
            .and_then(|d| d.text.as_deref())
            .unwrap_or_default();
        let text = text.trim();
        if text.is_empty() {
            return Err(refusal_of(
                errors::CAPTURE_NOTHING,
                "This dictation has no text.",
            ));
        }
        let most = slot.cfg.preset.capture.redeliver_ms;
        let at = row.delivered_at.unwrap_or(row.started_at);
        if self.now().saturating_sub(at) > most {
            let why = "This dictation is too old to insert again.";
            return Err(refusal_of(errors::CAPTURE_TOO_OLD, why));
        }
        let style = delivered
            .and_then(|d| d.style.clone())
            .unwrap_or(Style::Sentences);
        let evidence = end
            .and_then(|e| e.evidence.clone())
            .unwrap_or_else(Evidence::unknown);
        Ok((text.to_owned(), style, evidence))
    }

    /// Type a finished dictation's text again where the focus is now.
    async fn redeliver(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: &CaptureId,
        (text, style, evidence): (String, Style, Evidence),
    ) -> DeliveryReport {
        let Some(sink) = self.sink() else {
            return untyped(text, &super::typing_off(), None);
        };
        let at = match read_focus(self, sink.clone()).await {
            Ok(at) => at,
            Err(e) => return untyped(text, &e, None),
        };
        if let Some(code) = refusal(&at) {
            let e = SinkError::new(code, "This place does not take dictated text.");
            return untyped(text, &e, Some(&at));
        }
        let vocabulary = &terms_of(slot, capture);
        let place = Place {
            style,
            evidence,
            vocabulary,
        };
        put(sink, &slot.id, text, &at, place).await
    }
}

impl Host {
    /// Dictations of the caller's sessions, newest first: the shell sees
    /// every app's; a session named by another app is `capture.caller`.
    pub fn list_dictations(
        &self,
        caller: &Caller,
        filter: DictationFilter,
    ) -> Fut<'_, Page<DictationEntry>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let owner = caller.scope.app().cloned();
            let mut metas = harness_log::all_meta(&*me.deps.store, None).await?;
            if !filter.sessions.is_empty() {
                metas.retain(|m| filter.sessions.contains(&m.id));
                if metas.iter().any(|m| !caller.scope.sees(&m.app)) {
                    let why = "This app may not list these dictations.";
                    return Err(refusal_of(errors::CAPTURE_CALLER, why));
                }
            }
            metas.retain(|m| owner.as_ref().is_none_or(|o| &m.app == o));
            let text = filter.text.as_ref().map(|t| t.to_lowercase());
            let mut all = Vec::new();
            for meta in &metas {
                let events = me.events_of(meta).await;
                for row in dictations(&events) {
                    all.push(DictationEntry {
                        session: meta.id.clone(),
                        row,
                    });
                }
            }
            all.retain(|e| {
                let at = e.row.started_at;
                let said = e.row.delivered.as_ref().and_then(|d| d.text.as_deref());
                let said = said.unwrap_or_default().to_lowercase();
                filter.since.is_none_or(|s| at >= s)
                    && filter.until.is_none_or(|u| at < u)
                    && text.as_ref().is_none_or(|t| said.contains(t.as_str()))
            });
            all.sort_by_key(key);
            if let Some(after) = filter.cursor.as_deref().and_then(parse_cursor) {
                all.retain(|e| key(e) > after);
            }
            let limit = match filter.limit {
                0 => PAGE,
                n => n.min(PAGE_MAX),
            };
            let more = all.len() > limit;
            all.truncate(limit);
            let next = more.then(|| all.last().map(cursor_of)).flatten();
            Ok(Page { items: all, next })
        })
    }

    /// Insert a finished dictation's text at the current focus (paste
    /// last), with a token the person's press minted for exactly this
    /// (`Target::Redeliver`). Appends a second `capture.delivered` with
    /// `redelivery` set, and answers it.
    pub fn redeliver_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
        token: &UserActionToken,
    ) -> Fut<'_, CaptureDelivered> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let (capture, token) = (capture.clone(), token.clone());
        Box::pin(async move {
            let slot = me.controls(&caller, &session).await?;
            let found = me.redeliverable(&slot, &capture)?;
            let target = Target::Redeliver {
                capture: capture.clone(),
            };
            let scopes = &me.deps.scopes;
            if !scopes.verify_action(&caller, &token, &slot.id, &target) {
                return Err(HostError::MissingUserAction);
            }
            if !me.may_type(&slot, &capture) {
                let why = "This app may not type.";
                return Err(refusal_of(errors::CAPTURE_NOT_GRANTED, why));
            }
            let report = DeliveryReport {
                redelivery: true,
                ..me.redeliver(&slot, &capture, found).await
            };
            let input = CaptureInput::Delivered {
                capture,
                generation: 0,
                report,
            };
            let outs = me.apply(&slot, LoopInput::Capture(input)).await;
            let written = outs.iter().find_map(|o| match o {
                Output::Event(e) => match &e.event {
                    Event::CaptureDelivered(d) => Some(d.clone()),
                    _ => None,
                },
                _ => None,
            });
            written.ok_or(HostError::SessionFailed)
        })
    }

    /// The key locked a running dictation hands-free.
    pub fn lock_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
    ) -> Fut<'_, ()> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        Box::pin(async move {
            let slot = me.controls(&caller, &session).await?;
            let outs = me
                .apply(&slot, LoopInput::Capture(CaptureInput::Locked { capture }))
                .await;
            match refused(&outs) {
                true => Err(unknown()),
                false => Ok(()),
            }
        })
    }

    /// Remove one dictation's text from the log: `capture.redacted` is
    /// appended, and its transcript, its deliveries and its clean-up turn
    /// are written over without their text. Not while the session runs a
    /// turn or a capture, nor on a store that cannot write over events
    /// (`capture.no_redact`).
    pub fn redact_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
    ) -> Fut<'_, ()> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        Box::pin(async move {
            let slot = me.controls(&caller, &session).await?;
            let no = |why: &str| refusal_of(errors::CAPTURE_NO_REDACT, why);
            let busy = {
                let lp = lock(&slot.lp);
                lp.running() || !lp.captures().is_empty()
            };
            if busy {
                return Err(no("The session is busy."));
            }
            // A store that writes over nothing writes over events.
            if me.deps.store.replace(&slot.id, &[]).await.is_err() {
                return Err(no("This store cannot remove text."));
            }
            let input = CaptureInput::Redact {
                capture: capture.clone(),
            };
            if refused(&me.apply(&slot, LoopInput::Capture(input)).await) {
                return Err(unknown());
            }
            let events = own(lock(&slot.lp).events().to_vec(), &slot.id);
            let written = redaction(&events, &capture);
            let stored = me.deps.store.replace(&slot.id, &written).await;
            stored.map_err(|_| no("The text could not be removed."))
        })
    }

    /// The shaped text of an ended voice input or dictation, fitted to
    /// `context`, the composer's draft around its span. Nothing is typed.
    pub fn capture_text(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
        context: FitContext,
    ) -> Fut<'_, String> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        Box::pin(async move {
            let slot = me.controls(&caller, &session).await?;
            if me.capture_of(&slot, &capture).is_some() {
                let why = "This recording is still running.";
                return Err(refusal_of(errors::CAPTURE_RUNNING, why));
            }
            let events = own(lock(&slot.lp).events().to_vec(), &slot.id);
            let (start, end) = bounds(&events, &capture);
            let speech =
                |k: &CaptureKind| matches!(k, CaptureKind::VoiceInput | CaptureKind::Dictation);
            if !start.is_some_and(|s| speech(&s.kind)) {
                return Err(unknown());
            }
            let said = segments(&events, &capture);
            let said: Vec<&str> = said.iter().map(String::as_str).collect();
            let terms = terms_of(&slot, &capture);
            let rules = Rules {
                style: Style::Chat,
                tone: None,
                evidence: end
                    .and_then(|e| e.evidence.clone())
                    .unwrap_or_else(Evidence::unknown),
                spoken: slot.cfg.preset.capture.spoken.clone(),
                vocabulary: &terms,
                fillers: None,
                replacements: &[],
            };
            let input = ShapeInput {
                segments: &said,
                rules,
            };
            Ok(draft_text(&input, &context))
        })
    }
}
