// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the documents kit keeps per session: the files presented in the
//! current turn and each artifact's media type and version count.

use harness_core::*;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard};

/// The files a turn may present, across calls.
pub(super) const PRESENT_A_TURN: usize = 16;

/// An artifact's media type and its newest version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Kept {
    pub media_type: String,
    pub versions: u32,
}

#[derive(Default)]
struct Session {
    /// The turn counted and how many files it presented.
    turn: Option<(Option<TurnId>, usize)>,
    artifacts: BTreeMap<ArtifactId, Kept>,
}

/// The kit's per-session state.
#[derive(Default)]
pub(super) struct Ledger {
    sessions: Mutex<HashMap<SessionId, Session>>,
}

impl Ledger {
    fn lock(&self) -> MutexGuard<'_, HashMap<SessionId, Session>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Rebuild a session's artifacts from its log.
    pub fn open(&self, session: &SessionId, log: &[SessionEvent]) {
        let mut all = self.lock();
        let s = all.entry(session.clone()).or_default();
        s.artifacts.clear();
        for e in log {
            if let Event::Artifact(a) = &e.event {
                s.artifacts.insert(a.artifact.clone(), kept(a));
            }
        }
    }

    pub fn drop_sessions(&self, sessions: &[SessionId]) {
        let mut all = self.lock();
        for s in sessions {
            all.remove(s);
        }
    }

    /// Count `n` files presented in `turn`; false, counting nothing, when
    /// the turn would pass its limit.
    pub fn present(&self, session: &SessionId, turn: &Option<TurnId>, n: usize) -> bool {
        let mut all = self.lock();
        let s = all.entry(session.clone()).or_default();
        let done = match &s.turn {
            Some((t, done)) if t == turn => *done,
            _ => 0,
        };
        if done + n > PRESENT_A_TURN {
            return false;
        }
        s.turn = Some((turn.clone(), done + n));
        true
    }

    /// The session's artifact, when it has it.
    pub fn artifact(&self, session: &SessionId, id: &ArtifactId) -> Option<Kept> {
        let all = self.lock();
        all.get(session)?.artifacts.get(id).cloned()
    }

    /// How many artifacts the session has.
    pub fn artifacts(&self, session: &SessionId) -> usize {
        self.lock().get(session).map_or(0, |s| s.artifacts.len())
    }

    /// A version written.
    pub fn written(&self, session: &SessionId, a: &ArtifactEvent) {
        let mut all = self.lock();
        let s = all.entry(session.clone()).or_default();
        s.artifacts.insert(a.artifact.clone(), kept(a));
    }
}

fn kept(a: &ArtifactEvent) -> Kept {
    Kept {
        media_type: a.media_type.clone(),
        versions: a.version,
    }
}
