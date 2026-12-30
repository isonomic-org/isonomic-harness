// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The helper's key registration as the engine sees it, and a scripted
//! port for tests.

use super::{Binding, Chord, KeyEdge, KeyError, KeyState};
use harness_core::future::{iter, ready, BoxFuture, BoxStream};
use harness_core::senses::errors;
use std::sync::{Mutex, MutexGuard};

/// One frame from a key port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyFrame {
    /// A binding's chord went down or up.
    Edge(KeyEdge),
    /// Another key or a mouse button went down.
    Other {
        /// When, on the helper's clock.
        at_ms: u64,
    },
    /// A binding's state changed under secure keyboard entry.
    State {
        /// The binding.
        binding: Binding,
        /// Its state now.
        state: KeyState,
    },
}

impl KeyFrame {
    /// The event time of an edge or another key; `None` for a state.
    pub(super) fn at_ms(&self) -> Option<u64> {
        match self {
            KeyFrame::Edge(e) => Some(e.at_ms),
            KeyFrame::Other { at_ms } => Some(*at_ms),
            KeyFrame::State { .. } => None,
        }
    }
}

/// The helper's key registration, as the engine's driver sees it.
///
/// [`contract`](super::contract) is the suite every implementation passes.
pub trait KeyPort: Send + Sync {
    /// Register this set, replacing the last. On an error the old set stays.
    fn set<'a>(&'a self, set: &'a [(Binding, Chord)]) -> BoxFuture<'a, Result<(), KeyError>>;
    /// Listen for the cancel binding, or stop (only during a capture).
    fn arm_cancel(&self, on: bool) -> BoxFuture<'_, ()>;
    /// The frames so far, in event-time order.
    fn frames(&self) -> BoxStream<'static, KeyFrame>;
}

/// A key port for tests: frames are queued by the test and read in event
/// time order.
#[derive(Default)]
pub struct ScriptedKeys(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    set: Vec<(Binding, Chord)>,
    armed: bool,
    refuse: bool,
    queued: Vec<KeyFrame>,
    states: Vec<(Binding, KeyState)>,
}

impl ScriptedKeys {
    /// A port with nothing registered.
    pub fn new() -> Self {
        Self::default()
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn edge(&self, binding: Binding, down: bool, at_ms: u64) {
        let mut s = self.inner();
        let registered = s.set.iter().any(|(b, _)| *b == binding);
        if registered && (binding != Binding::Cancel || s.armed) {
            let edge = KeyEdge {
                binding,
                down,
                at_ms,
                external: false,
            };
            s.queued.push(KeyFrame::Edge(edge));
        }
    }

    /// The binding's chord goes down at `at_ms`.
    pub fn press(&self, binding: Binding, at_ms: u64) {
        self.edge(binding, true, at_ms);
    }

    /// The binding's chord goes up at `at_ms`.
    pub fn release(&self, binding: Binding, at_ms: u64) {
        self.edge(binding, false, at_ms);
    }

    /// Another key goes down at `at_ms`.
    pub fn other(&self, at_ms: u64) {
        self.inner().queued.push(KeyFrame::Other { at_ms });
    }

    /// The binding's state under secure keyboard entry; a frame only on a
    /// change.
    pub fn state(&self, binding: Binding, state: KeyState) {
        let mut s = self.inner();
        let was = s
            .states
            .iter()
            .find(|(b, _)| *b == binding)
            .map(|(_, st)| *st);
        if was.unwrap_or(KeyState::Ok) != state {
            s.states.retain(|(b, _)| *b != binding);
            s.states.push((binding, state));
            s.queued.push(KeyFrame::State { binding, state });
        }
    }

    /// The next `set` fails with `senses.unavailable`.
    pub fn refuse_next_set(&self) {
        self.inner().refuse = true;
    }

    /// Whether the cancel binding is listened for.
    pub fn armed(&self) -> bool {
        self.inner().armed
    }
}

impl KeyPort for ScriptedKeys {
    fn set<'a>(&'a self, set: &'a [(Binding, Chord)]) -> BoxFuture<'a, Result<(), KeyError>> {
        let mut s = self.inner();
        if std::mem::take(&mut s.refuse) {
            let refused = KeyError {
                code: errors::SENSES_UNAVAILABLE,
                bindings: Vec::new(),
            };
            return ready(Err(refused));
        }
        s.set = set.to_vec();
        ready(Ok(()))
    }

    fn arm_cancel(&self, on: bool) -> BoxFuture<'_, ()> {
        self.inner().armed = on;
        ready(())
    }

    fn frames(&self) -> BoxStream<'static, KeyFrame> {
        let mut frames = std::mem::take(&mut self.inner().queued);
        // Stable: frames of one time keep their order; a state frame keeps
        // its place after what came before it.
        let mut last = 0;
        let keys: Vec<u64> = frames
            .iter()
            .map(|f| {
                last = f.at_ms().unwrap_or(last);
                last
            })
            .collect();
        let mut keyed: Vec<(u64, KeyFrame)> = keys.into_iter().zip(frames.drain(..)).collect();
        keyed.sort_by_key(|(at, _)| *at);
        iter(keyed.into_iter().map(|(_, f)| f).collect())
    }
}
