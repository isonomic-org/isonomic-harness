// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures a restart left behind. Loading a session seals the captures
//! its log left open (`capture.end {failed, capture.interrupted}`); the
//! listener may still hold one and its mark may still show. Each is
//! cancelled at the listener and its mark taken away; one where either
//! breaks is tried again at the next watchdog tick, as a screen watch the
//! desktop would not stop is.

use super::Senses;
use crate::exec::{lock, CatchUnwind};
use crate::host::Inner;
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::Output;
use std::sync::Arc;

/// The captures that sealing the log of a loaded session ended.
pub(crate) fn sealed(outs: &[Output]) -> Vec<CaptureId> {
    let end = |o: &Output| match o {
        Output::Event(e) => match &e.event {
            Event::CaptureEnd(end) => {
                let code = end.error.as_ref().map(|e| e.code.as_str());
                (code == Some(errors::CAPTURE_INTERRUPTED)).then(|| end.capture.clone())
            }
            _ => None,
        },
        _ => None,
    };
    outs.iter().filter_map(end).collect()
}

impl Inner {
    /// A session was loaded with `sealed` captures, or could not be: the
    /// listener lets go of each, and of any capture of the session it
    /// still holds, and their marks go away.
    pub(crate) async fn unhear_orphans(&self, id: &SessionId, sealed: Vec<CaptureId>) {
        let Some(senses) = &self.senses else { return };
        let held = senses.listener.busy().filter(|(s, _)| s == id);
        let all = sealed.into_iter().map(|c| (id.clone(), c)).chain(held);
        lock(&senses.orphans).extend(all);
        let_go(senses).await;
    }

    /// Try again the captures the listener or the mark would not let go.
    pub(crate) fn retry_unheard(self: &Arc<Self>) {
        let Some(senses) = self.senses.clone() else {
            return;
        };
        if lock(&senses.orphans).is_empty() {
            return;
        }
        self.deps
            .spawner
            .spawn(Box::pin(async move { let_go(&senses).await }));
    }
}

/// Cancel each orphan at the listener and take its mark away; one where
/// either breaks stays for the next try.
async fn let_go(senses: &Senses) {
    let all: Vec<(SessionId, CaptureId)> = lock(&senses.orphans).iter().cloned().collect();
    for (s, c) in all {
        let gone = async {
            senses.listener.cancel(&s, &c).await;
            if let Some(mark) = &senses.indicator {
                mark.clear(&s, &c).await;
            }
        };
        if CatchUnwind(Box::pin(gone)).await.is_ok() {
            lock(&senses.orphans).remove(&(s, c));
        }
    }
}
