// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a person does with a running capture: stop it with their notes,
//! cancel it, pause and resume a meeting, and run a finish again.

use super::{failed, refused, unknown};
use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::capture::CaptureKind;
use harness_core::future::BoxFuture;
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::{CaptureInfo, CaptureInput, Input as LoopInput, Output};
use harness_senses::SenseError;
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The most characters of notes a person adds when stopping.
const NOTES_MAX: usize = 20_000;

/// What the person adds when stopping a capture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StopInput {
    /// Their own notes, at most 20,000 characters.
    pub notes: Option<String>,
    /// Do nothing more with the capture.
    pub discard: bool,
}

impl Inner {
    /// The session, for a caller that may act on its captures.
    pub(super) async fn controls(
        self: &Arc<Self>,
        caller: &Caller,
        session: &SessionId,
    ) -> Result<Arc<Slot>, HostError> {
        let slot = self.load(caller, session).await?;
        if harness_policy::may_answer(&caller.scope, &slot.app).is_err() {
            let why = "This app may not change this recording.";
            return Err(failed(SenseError::new(errors::CAPTURE_CALLER, why)));
        }
        Ok(slot)
    }

    async fn tell(self: &Arc<Self>, slot: &Arc<Slot>, input: CaptureInput) -> Vec<Output> {
        self.apply(slot, LoopInput::Capture(input)).await
    }

    /// The open audio capture `capture` of the session.
    fn open_capture(slot: &Slot, capture: &CaptureId) -> Result<CaptureInfo, HostError> {
        let open = lock(&slot.lp).captures();
        open.into_iter()
            .find(|c| c.capture == *capture)
            .ok_or_else(unknown)
    }

    /// Pause a meeting: the listener holds the sound, the mark says so.
    pub(super) async fn pause_meeting(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: CaptureId,
    ) -> Result<Millis, HostError> {
        let senses = self.senses.as_ref().ok_or_else(|| failed(super::off()))?;
        senses
            .listener
            .pause(&slot.id, &capture)
            .await
            .map_err(failed)?;
        // The loop holds a meeting's pause to its longest.
        let until = Some(self.now() + harness_senses::capture::PAUSE_MAX_MS);
        self.tell(slot, CaptureInput::Paused { capture, until })
            .await;
        Ok(0)
    }

    /// Resume a meeting: by the person's hand, while its permissions stand.
    pub(super) async fn resume_meeting(
        self: &Arc<Self>,
        (caller, slot): (&Caller, &Arc<Slot>),
        c: CaptureInfo,
        token: Option<&UserActionToken>,
    ) -> Result<(), HostError> {
        if c.phase != harness_loop::CapturePhase::Paused {
            let why = "This recording is not paused.";
            return Err(failed(SenseError::new(errors::CAPTURE_STATE, why)));
        }
        let target = Target::Resume {
            capture: c.capture.clone(),
        };
        // The grants first: a resume they refuse leaves the person's token
        // unspent.
        if !self.may_go_on(slot, &c) {
            let why = "This app may no longer listen.";
            return Err(failed(SenseError::new(errors::CAPTURE_NOT_GRANTED, why)));
        }
        let scopes = &self.deps.scopes;
        if !token.is_some_and(|t| scopes.verify_action(caller, t, &slot.id, &target)) {
            return Err(HostError::MissingUserAction);
        }
        let senses = self.senses.as_ref().ok_or_else(|| failed(super::off()))?;
        let listener = &senses.listener;
        listener
            .resume(&slot.id, &c.capture)
            .await
            .map_err(failed)?;
        let capture = c.capture;
        self.tell(
            slot,
            CaptureInput::Paused {
                capture,
                until: None,
            },
        )
        .await;
        Ok(())
    }
}

impl Host {
    /// Stop a capture: what was already said is still written down, a
    /// dictation is typed where the person is now, and a meeting's
    /// transcript, with the notes, becomes a turn. `discard` throws it
    /// away: nothing more is written down or done. For those who may start
    /// one; it needs no token, since stopping is always safe.
    pub fn stop_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
        input: StopInput,
    ) -> Fut<'_, ()> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        Box::pin(async move {
            let notes = checked_notes(input.notes)?;
            let slot = me.controls(&caller, &session).await?;
            let stop = CaptureInput::Stop {
                capture,
                discard: input.discard,
                notes,
            };
            match refused(&me.tell(&slot, stop).await) {
                true => Err(unknown()),
                false => Ok(()),
            }
        })
    }

    /// End a capture at once: what is not yet written down is dropped and
    /// nothing more is done with it.
    pub fn cancel_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
    ) -> Fut<'_, ()> {
        let input = StopInput {
            notes: None,
            discard: true,
        };
        self.stop_capture(caller, session, capture, input)
    }

    /// Run the finish of an ended capture again: a meeting that failed
    /// before its notes becomes a turn after all. The turn's id, or `None`
    /// when no turn was made; `capture.running` while it still listens.
    pub fn finish_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
        input: StopInput,
    ) -> Fut<'_, Option<TurnId>> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        Box::pin(async move {
            let notes = checked_notes(input.notes)?;
            let slot = me.controls(&caller, &session).await?;
            if Inner::open_capture(&slot, &capture).is_ok() {
                let why = "This recording is still running.";
                return Err(failed(SenseError::new(errors::CAPTURE_RUNNING, why)));
            }
            let outs = me
                .tell(&slot, CaptureInput::Finish { capture, notes })
                .await;
            if refused(&outs) {
                return Err(unknown());
            }
            let turn = outs.iter().find_map(|o| match o {
                Output::Event(e) => match &e.event {
                    Event::TurnStart(t) if t.capture.is_some() => e.turn.clone(),
                    _ => None,
                },
                _ => None,
            });
            Ok(turn)
        })
    }

    /// The captures that listen, or whose text is being typed: the caller's
    /// own app's, or every app's for the shell.
    pub fn list_captures(&self, caller: &Caller) -> Vec<CaptureInfo> {
        let slots: Vec<Arc<Slot>> = lock(&self.0.state).sessions.values().cloned().collect();
        slots
            .iter()
            .filter(|s| caller.scope.sees(&s.app))
            .flat_map(|s| lock(&s.lp).captures())
            .collect()
    }
}

/// Notes within their bound.
fn checked_notes(notes: Option<String>) -> Result<Option<String>, HostError> {
    match notes {
        Some(n) if n.chars().count() > NOTES_MAX => Err(HostError::InvalidInput(format!(
            "notes: at most {NOTES_MAX} characters"
        ))),
        Some(n) if n.trim().is_empty() => Ok(None),
        other => Ok(other),
    }
}

/// Whether the open capture is a meeting.
pub(super) fn is_meeting(slot: &Slot, capture: &CaptureId) -> Option<CaptureInfo> {
    let open = Inner::open_capture(slot, capture).ok()?;
    (open.kind == CaptureKind::Meeting).then_some(open)
}
