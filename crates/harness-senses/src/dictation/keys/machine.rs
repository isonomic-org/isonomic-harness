// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The key state machine's transitions (rules 7.1, 7.2, 7.5). Every time
//! is an event's own time, so a release that reaches the machine late is
//! judged as it happened.

use super::{Binding, KeyEdge, KeyEffect, KeySettings, Mode};

/// A key-down this soon after the last of the same binding is a bounce.
const DEBOUNCE_MS: u64 = 30;
/// A release waits this long for an auto-repeat press that takes it back.
const DEFER_MS: u64 = 50;

/// The capture this machine started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Active {
    binding: Binding,
    pressed_at: u64,
    locked: bool,
    /// Started locked by a double tap, at this time.
    tapped_at: Option<u64>,
    /// The key is down.
    held: bool,
}

/// A start press while busy, kept for when the capture is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Remembered {
    binding: Binding,
    pressed_at: u64,
    held: bool,
    locked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Active(Active),
    /// Stopped; the pipeline has not drained.
    Busy,
}

/// The pure key state machine (rules 7.1, 7.2, 7.5).
#[derive(Clone, Debug)]
pub struct KeyMachine {
    settings: KeySettings,
    phase: Phase,
    /// A release that waits: its time.
    deferred: Option<u64>,
    /// The last accepted key-down of each binding.
    downs: Vec<(Binding, u64)>,
    /// The last release of each start binding, for a double tap, and
    /// whether another key went down since.
    released: Option<(Binding, u64, bool)>,
    remembered: Option<Remembered>,
}

impl KeyMachine {
    /// Idle, with these settings.
    pub fn new(settings: KeySettings) -> Self {
        KeyMachine {
            settings: settings.clamped(),
            phase: Phase::Idle,
            deferred: None,
            downs: Vec::new(),
            released: None,
            remembered: None,
        }
    }

    /// Change the settings; takes effect at once (rule 7.1.8).
    pub fn set(&mut self, settings: KeySettings) {
        self.settings = settings.clamped();
    }

    /// A key edge.
    pub fn edge(&mut self, e: KeyEdge) -> Vec<KeyEffect> {
        let mut out = self.judge(e.at_ms);
        if e.down {
            let last = self
                .downs
                .iter()
                .find(|(b, _)| *b == e.binding)
                .map(|(_, at)| *at);
            if !e.external && last.is_some_and(|l| e.at_ms.saturating_sub(l) < DEBOUNCE_MS) {
                return out;
            }
            self.downs.retain(|(b, _)| *b != e.binding);
            self.downs.push((e.binding, e.at_ms));
            out.extend(self.down(e.binding, e.at_ms));
        } else {
            out.extend(self.up(e.binding, e.at_ms));
        }
        out
    }

    /// Another key or a mouse button went down at `at_ms` (voids a double tap).
    pub fn other_key(&mut self, at_ms: u64) {
        let _ = at_ms;
        if let Some((_, _, voided)) = &mut self.released {
            *voided = true;
        }
    }

    /// Time passed. Call at least every 10 ms while `wants_tick()`.
    pub fn tick(&mut self, now_ms: u64) -> Vec<KeyEffect> {
        self.judge(now_ms)
    }

    /// A deferred release or a pending decision exists.
    pub fn wants_tick(&self) -> bool {
        self.deferred.is_some()
    }

    /// The engine's answer to a `Start`: false returns the machine to idle.
    pub fn start_result(&mut self, ok: bool) {
        if !ok && matches!(self.phase, Phase::Active(_)) {
            self.idle();
        }
    }

    /// The capture this machine started reached its end. May start a
    /// remembered press.
    pub fn finished(&mut self, now_ms: u64) -> Vec<KeyEffect> {
        let _ = now_ms;
        self.idle();
        let Some(r) = self.remembered.take() else {
            return Vec::new();
        };
        self.phase = Phase::Active(Active {
            binding: r.binding,
            pressed_at: r.pressed_at,
            locked: r.locked,
            tapped_at: None,
            held: r.held,
        });
        vec![start(r.binding, r.pressed_at, r.locked)]
    }

    /// The capture was cancelled by something other than this machine.
    pub fn cancelled(&mut self) {
        self.remembered = None;
        self.idle();
    }

    /// The running capture is hands-free.
    pub fn is_locked(&self) -> bool {
        matches!(self.phase, Phase::Active(a) if a.locked)
    }

    /// A capture is listening or its pipeline has not drained.
    pub fn is_busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    fn idle(&mut self) {
        self.phase = Phase::Idle;
        self.deferred = None;
    }

    /// A deferred release whose window has passed by `now` is judged.
    fn judge(&mut self, now: u64) -> Vec<KeyEffect> {
        let Some(at) = self.deferred.filter(|at| now >= at + DEFER_MS) else {
            return Vec::new();
        };
        self.deferred = None;
        let Phase::Active(mut a) = self.phase else {
            return Vec::new();
        };
        a.held = false;
        let long = at.saturating_sub(a.pressed_at) >= u64::from(self.settings.hold_ms);
        let binding = a.binding;
        match (self.settings.mode, long) {
            (_, true) => {
                self.phase = Phase::Busy;
                vec![KeyEffect::Stop { binding }]
            }
            (Mode::HoldOrTap, false) => {
                a.locked = true;
                self.phase = Phase::Active(a);
                vec![KeyEffect::Lock { binding }]
            }
            _ => {
                self.idle();
                vec![KeyEffect::Discard { binding }]
            }
        }
    }

    fn down(&mut self, binding: Binding, at: u64) -> Vec<KeyEffect> {
        match binding {
            Binding::PasteLast => return vec![KeyEffect::PasteLast],
            Binding::Cancel => return self.cancel(),
            _ => {}
        }
        match self.phase {
            Phase::Idle => self.begin(binding, at),
            Phase::Busy => {
                self.remember(binding, at);
                Vec::new()
            }
            Phase::Active(a) if a.binding != binding => Vec::new(),
            Phase::Active(mut a) => {
                if self.deferred.take().is_some() {
                    // Auto-repeat: the release is taken back.
                    a.held = true;
                    self.phase = Phase::Active(a);
                    return Vec::new();
                }
                let hands_free = a.locked || self.settings.mode == Mode::Toggle;
                if !hands_free {
                    return Vec::new();
                }
                let window = u64::from(self.settings.double_tap_ms);
                if a.tapped_at.is_some_and(|t| at.saturating_sub(t) < window) {
                    self.idle();
                    return vec![KeyEffect::Cancel { binding }];
                }
                self.phase = Phase::Busy;
                self.deferred = None;
                vec![KeyEffect::Stop { binding }]
            }
        }
    }

    fn begin(&mut self, binding: Binding, at: u64) -> Vec<KeyEffect> {
        let s = self.settings;
        let tap = s.mode == Mode::Hold && s.double_tap_lock;
        let doubled = self.released.is_some_and(|(b, r, voided)| {
            tap && b == binding && !voided && at.saturating_sub(r) < u64::from(s.double_tap_ms)
        });
        self.released = None;
        self.phase = Phase::Active(Active {
            binding,
            pressed_at: at,
            locked: doubled,
            tapped_at: doubled.then_some(at),
            held: true,
        });
        vec![start(binding, at, doubled)]
    }

    fn remember(&mut self, binding: Binding, at: u64) {
        if !binding.starts() {
            return;
        }
        if self.settings.mode == Mode::Toggle && self.remembered.is_some() {
            self.remembered = None;
            return;
        }
        if self.remembered.is_none() {
            self.remembered = Some(Remembered {
                binding,
                pressed_at: at,
                held: true,
                locked: false,
            });
        }
    }

    fn up(&mut self, binding: Binding, at: u64) -> Vec<KeyEffect> {
        if binding.starts() {
            self.released = Some((binding, at, false));
        }
        if let Some(r) = self.remembered.filter(|r| r.binding == binding && r.held) {
            let long = at.saturating_sub(r.pressed_at) >= u64::from(self.settings.hold_ms);
            self.remembered = match (self.settings.mode, long) {
                (Mode::Toggle, _) => Some(Remembered { held: false, ..r }),
                (Mode::HoldOrTap, false) => Some(Remembered {
                    held: false,
                    locked: true,
                    ..r
                }),
                _ => None,
            };
            return Vec::new();
        }
        match self.phase {
            Phase::Active(a) if a.binding == binding && a.held => {
                let hands_free = a.locked || self.settings.mode == Mode::Toggle;
                if hands_free {
                    self.phase = Phase::Active(Active { held: false, ..a });
                } else if self.deferred.is_none() {
                    self.deferred = Some(at);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn cancel(&mut self) -> Vec<KeyEffect> {
        self.remembered = None;
        match self.phase {
            Phase::Active(a) => {
                self.idle();
                vec![KeyEffect::Cancel { binding: a.binding }]
            }
            _ => Vec::new(),
        }
    }
}

fn start(binding: Binding, pressed_at: u64, locked: bool) -> KeyEffect {
    KeyEffect::Start {
        binding,
        pressed_at,
        locked,
        polish: binding == Binding::DictatePolish,
    }
}

#[cfg(test)]
#[path = "machine_tests.rs"]
mod tests;
