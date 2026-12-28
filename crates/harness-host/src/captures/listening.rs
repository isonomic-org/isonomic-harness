// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The task of one capture: it starts the listener once the log says so,
//! feeds what it hears to the loop, and lets it go.

use super::{closed, refused, unavailable, Hold, Senses};
use crate::cancel::unless_cancelled;
use crate::exec::{lock, CatchUnwind};
use crate::host::{Inner, Slot};
use crate::traits::CancelToken;
use harness_core::future::next;
use harness_core::*;
use harness_loop::{CaptureInput, CapturePhase, Input as LoopInput};
use harness_senses::{EndReason, Heard, ListenSpec, SenseError, SenseResult};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

/// How long a listener may take to begin: it may load a model first.
const LISTEN_WAIT_MS: u64 = 30_000;

/// The answer of a task to the call that waits for it. One is always
/// given: a task that ends without one has let the capture go.
#[derive(Clone, Default)]
pub(super) struct Reply(Arc<Mutex<Waiting>>);

/// The answer, once there is one, and who waits for it.
type Waiting = (Option<SenseResult<()>>, Option<Waker>);

impl Reply {
    pub(super) fn give(&self, answer: SenseResult<()>) {
        let mut slot = lock(&self.0);
        if slot.0.is_none() {
            slot.0 = Some(answer);
        }
        if let Some(w) = slot.1.take() {
            w.wake();
        }
    }

    pub(super) async fn wait(self) -> SenseResult<()> {
        std::future::poll_fn(|cx| {
            let mut slot = lock(&self.0);
            match slot.0.take() {
                Some(answer) => Poll::Ready(answer),
                None => {
                    slot.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}

impl Inner {
    /// One capture's stream, item by item, until it ends; `None` once the
    /// loop is done with it. Only what is asked of the listener is dropped
    /// when `token` is cancelled: the session's own work, a flush part way
    /// through, is always finished.
    async fn listen(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        (senses, token): (&Senses, &CancelToken),
        spec: ListenSpec,
        reply: &Reply,
    ) -> Option<EndReason> {
        let id = spec.capture.clone();
        let listener = senses.listener.clone();
        let start = CatchUnwind(Box::pin(async move { listener.start(spec).await }));
        let start = self.within(LISTEN_WAIT_MS, start);
        let mut stream = match unless_cancelled(token, start).await? {
            Some(Ok(Ok(stream))) => stream,
            Some(Ok(Err(e))) => return Some(EndReason::Failed(e)),
            Some(Err(_)) => return Some(EndReason::Failed(unavailable("Listening failed."))),
            None => return Some(EndReason::Failed(unavailable("Listening did not begin."))),
        };
        reply.give(Ok(()));
        // Stopped before it had begun: the listener did not hear that.
        let phase = self.capture_of(slot, &id)?.phase;
        if !matches!(
            phase,
            CapturePhase::Starting | CapturePhase::Listening | CapturePhase::Locked
        ) {
            let stop = async { senses.listener.stop(&slot.id, &id).await };
            let _ = unless_cancelled(token, CatchUnwind(Box::pin(stop))).await?;
        }
        loop {
            let heard = CatchUnwind(Box::pin(next(&mut stream)));
            let heard = match unless_cancelled(token, heard).await? {
                Ok(Some(Heard::Ended(why))) => return Some(why),
                Ok(Some(heard)) => heard,
                Ok(None) => return Some(EndReason::Failed(unavailable("Listening ended early."))),
                Err(_) => return Some(EndReason::Failed(unavailable("Listening failed."))),
            };
            let capture = id.clone();
            let ends = matches!(heard, Heard::Final(_))
                && !self.may_go_on(slot, &self.capture_of(slot, &id)?);
            let input = match ends {
                true => CaptureInput::Revoked { capture },
                false => CaptureInput::Heard { capture, heard },
            };
            if refused(&self.apply(slot, LoopInput::Capture(input)).await) {
                return None;
            }
        }
    }
}

/// The task of one capture: it has the listener until the stream is gone.
pub(super) async fn listening(
    me: Arc<Inner>,
    slot: Arc<Slot>,
    (hold, token): (Hold, CancelToken),
    (spec, seq): (ListenSpec, Seq),
    reply: Reply,
) {
    let capture = spec.capture.clone();
    me.flush(&slot).await;
    // Another flush may have its start: nothing listens before the log
    // says so. A log that cannot be written cancels the token.
    let saved = unless_cancelled(&token, slot.hub.reached(seq)).await;
    let why = match saved {
        Some(()) => me.listen(&slot, (&hold.senses, &token), spec, &reply).await,
        None => None,
    };
    // The next capture may start as soon as this one's end is in the log.
    drop(hold);
    lock(&slot.captures).remove(&capture);
    let Some(why) = why else {
        // The loop has already ended it: with its error, if it failed.
        return reply.give(Err(ended_with(&slot, &capture).unwrap_or_else(closed)));
    };
    let answer = match &why {
        EndReason::Failed(e) => Err(e.clone()),
        _ => Ok(()),
    };
    let heard = Heard::Ended(why);
    let input = CaptureInput::Heard { capture, heard };
    me.apply(&slot, LoopInput::Capture(input)).await;
    reply.give(answer);
}

/// The error a capture's end recorded, when the loop ended it failing.
fn ended_with(slot: &Slot, capture: &CaptureId) -> Option<SenseError> {
    let lp = lock(&slot.lp);
    lp.events().iter().rev().find_map(|e| match &e.event {
        Event::CaptureEnd(c) if c.capture == *capture => {
            let e = c.error.as_ref()?;
            let code = harness_core::senses::errors::ALL
                .iter()
                .find(|k| **k == e.code)?;
            Some(SenseError::new(code, e.message.clone()))
        }
        _ => None,
    })
}
