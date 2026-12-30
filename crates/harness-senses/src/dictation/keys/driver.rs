// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The engine's key driver (rules 7.4, 7.5, 7.13): a port's frames, the
//! machine, the keys' health and the confirm before a long capture is
//! cancelled, as effects. Pure: the engine feeds it.

use super::{Binding, KeyEffect, KeyFrame, KeyMachine, KeySettings, KeyState};

/// Under this a cancel press cancels at once.
const SHORT_MS: u64 = 5_000;
/// A second cancel press within this of the first confirms.
const CONFIRM_MS: u64 = 3_000;

/// The confirm before a long capture is cancelled (rule 7.13.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CancelConfirm {
    started_at: u64,
    asked_at: Option<u64>,
}

impl CancelConfirm {
    /// A capture began listening at `started_at`.
    pub fn new(started_at: u64) -> Self {
        CancelConfirm {
            started_at,
            asked_at: None,
        }
    }

    /// A cancel press at `at_ms`: true cancels now, false asks first.
    pub fn press(&mut self, at_ms: u64) -> bool {
        if at_ms.saturating_sub(self.started_at) < SHORT_MS {
            return true;
        }
        if self
            .asked_at
            .is_some_and(|a| at_ms.saturating_sub(a) <= CONFIRM_MS)
        {
            return true;
        }
        self.asked_at = Some(at_ms);
        false
    }
}

/// Joins a port's frames, the machine, key health and the cancel confirm
/// into effects (rules 7.4, 7.5, 7.13). Pure: the engine feeds it.
#[derive(Clone, Debug)]
pub struct KeyDriver {
    machine: KeyMachine,
    states: Vec<(Binding, KeyState)>,
    confirm: Option<CancelConfirm>,
    microphone: bool,
}

impl KeyDriver {
    /// Idle, with these settings.
    pub fn new(settings: KeySettings) -> Self {
        KeyDriver {
            machine: KeyMachine::new(settings),
            states: Vec::new(),
            confirm: None,
            microphone: false,
        }
    }

    fn state(&self, binding: Binding) -> KeyState {
        let found = self.states.iter().find(|(b, _)| *b == binding);
        found.map_or(KeyState::Ok, |(_, s)| *s)
    }

    /// A frame from the port.
    pub fn frame(&mut self, f: KeyFrame) -> Vec<KeyEffect> {
        let e = match f {
            KeyFrame::Other { at_ms } => {
                self.machine.other_key(at_ms);
                return Vec::new();
            }
            KeyFrame::State { binding, state } => {
                self.states.retain(|(b, _)| *b != binding);
                self.states.push((binding, state));
                return Vec::new();
            }
            KeyFrame::Edge(e) => e,
        };
        if e.down && self.state(e.binding) == KeyState::Blocked {
            return vec![KeyEffect::Notice("key_blocked")];
        }
        let starts = matches!(e.binding, Binding::Dictate | Binding::DictatePolish);
        if e.down && starts && self.microphone && !self.machine.is_busy() {
            return vec![KeyEffect::Notice("busy")];
        }
        let cancel = e.down && e.binding == Binding::Cancel && self.machine.is_busy();
        if let (true, Some(confirm)) = (cancel, self.confirm.as_mut()) {
            if !confirm.press(e.at_ms) {
                return vec![KeyEffect::Notice("confirm_cancel")];
            }
        }
        let out = self.machine.edge(e);
        self.settle(&out);
        out
    }

    /// A capture ended by a cancel or a discard: the confirm goes.
    fn settle(&mut self, out: &[KeyEffect]) {
        let ended =
            |e: &KeyEffect| matches!(e, KeyEffect::Cancel { .. } | KeyEffect::Discard { .. });
        if out.iter().any(ended) {
            self.confirm = None;
        }
    }

    /// As `KeyMachine::tick`.
    pub fn tick(&mut self, now_ms: u64) -> Vec<KeyEffect> {
        let out = self.machine.tick(now_ms);
        self.settle(&out);
        out
    }

    /// The capture began listening (`Ready`) at `at_ms`: arms the confirm.
    pub fn listening(&mut self, at_ms: u64) {
        self.confirm = Some(CancelConfirm::new(at_ms));
    }

    /// Another kind of capture holds the microphone, or released it.
    pub fn microphone_held(&mut self, held: bool) {
        self.microphone = held;
    }

    /// As `KeyMachine::start_result`.
    pub fn start_result(&mut self, ok: bool) {
        self.machine.start_result(ok);
        if !ok {
            self.confirm = None;
        }
    }

    /// As `KeyMachine::finished`.
    pub fn finished(&mut self, now_ms: u64) -> Vec<KeyEffect> {
        self.confirm = None;
        self.machine.finished(now_ms)
    }

    /// As `KeyMachine::cancelled`.
    pub fn cancelled(&mut self) {
        self.confirm = None;
        self.machine.cancelled();
    }

    /// The machine, to read.
    pub fn machine(&self) -> &KeyMachine {
        &self.machine
    }
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
