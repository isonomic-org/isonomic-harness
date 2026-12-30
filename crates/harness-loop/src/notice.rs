// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notices. Two kinds reach the log without a tool call:
//!
//! - Engine notices (`Input::Notice`): events about the session, such as
//!   a process that ended. One is written at once when no step is open;
//!   otherwise it is held and written, in arrival order, when that step
//!   ends (or, at the latest, directly before the next `step.start`), so
//!   it never falls between a step's start and its end. A notice never
//!   starts a turn. A session that fails writes what it holds before its
//!   failed status. A loop that panicked is rebuilt from its log, so what
//!   it held is gone with it; a notice says only that a process ended,
//!   which the next read of that process says again.
//! - Text notices ([`Notice`], `Input::TextNotice`): a line the harness
//!   adds to the conversation, a `system` event with origin `notice` that
//!   a request shows as one user message `[Notice] <text>`. They wait in
//!   a queue (memory only) and are written before a reply step of an open
//!   turn, at most [`NOTICES_PER_STEP`] at a time, in arrival order; with
//!   no turn open they wait for the next one. Notices that must outlast a
//!   restart are worked out from the log instead: the stale list, a files
//!   rewind, plan mode after a summary.

use crate::machine::Phase;
use crate::Session;
use harness_core::lists::{self, STALE_STEPS};
use harness_core::*;

pub use harness_core::lists::STALE_LIST;

/// A line the harness adds to the conversation, logged as a `system`
/// event with origin `notice`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// The text the model reads after `[Notice] `.
    pub text: String,
    /// The text quotes untrusted content.
    pub untrusted: bool,
}

impl Notice {
    /// A notice of the harness's own words.
    pub fn plain(text: impl Into<String>) -> Self {
        Notice {
            text: text.into(),
            untrusted: false,
        }
    }
}

/// The most text notices written before one model step.
pub const NOTICES_PER_STEP: usize = 4;
/// Plan mode turned on, or is still on after a summary.
pub const PLAN_MODE_ON: &str =
    "Plan mode: look around and ask questions, change nothing, then call plan with your steps.";
/// Plan mode turned off by the person.
pub const PLAN_MODE_OFF: &str = "Plan mode is off.";
/// The files of the session were rewound.
pub const FILES_REWOUND: &str = "Files were put back to how they were before an earlier turn; \
your earlier edits after that point are gone.";
/// A turn continued after a restart.
pub const RESTARTED: &str = "The app restarted while you were working. \
Go on from where you stopped; check what was already done.";
/// A helper at its step or wall limit, before its grace step.
pub const OUT_OF_ROOM: &str = "You are out of room. Reply now with your report.";

impl Session {
    /// Whether a step is open: started and not yet ended.
    fn step_open(&self) -> bool {
        self.turn
            .as_ref()
            .is_some_and(|t| !matches!(t.phase, Phase::Between))
    }

    /// An engine notice: written now, or held for the next step's start.
    pub(crate) fn notice(&mut self, event: Event) {
        if self.step_open() {
            self.notices.push(event);
        } else {
            self.emit_apart(event);
        }
    }

    /// Write the held engine notices, in the order they came.
    pub(crate) fn write_notices(&mut self) {
        for event in std::mem::take(&mut self.notices) {
            self.emit_apart(event);
        }
    }

    /// Queue a text notice for the next reply step.
    pub(crate) fn queue_notice(&mut self, notice: Notice) {
        self.queued.push_back(notice);
    }

    /// Before a reply step of an open turn: the notices the log calls
    /// for, then up to [`NOTICES_PER_STEP`] queued ones, in arrival order.
    pub(crate) fn flush_notices(&mut self) {
        if self.turn.is_none() {
            return;
        }
        for text in self.derived_notices() {
            self.queued.push_front(Notice::plain(text));
        }
        for _ in 0..NOTICES_PER_STEP {
            let Some(n) = self.queued.pop_front() else {
                break;
            };
            self.write_notice(n);
        }
        if let Some(text) = self.stale_list() {
            self.write_notice(Notice::plain(text));
        }
    }

    fn write_notice(&mut self, n: Notice) {
        let event = Event::System(System {
            origin: SystemOrigin::Notice,
            text: n.text,
            untrusted: n.untrusted,
            context: None,
            memory: Vec::new(),
            memory_policy: None,
            memory_layout: None,
        });
        self.emit(None, event);
    }

    /// The notices a log calls for that it does not hold yet: a files
    /// rewind's, and plan mode's after a summary while it is on.
    fn derived_notices(&self) -> Vec<String> {
        let mut out = Vec::new();
        let (mut rewound, mut summarized) = (false, false);
        for e in &self.events {
            match &e.event {
                Event::Rewound(r) if r.what == RewindWhat::Files && r.undoes.is_none() => {
                    rewound = true
                }
                Event::Compacted(c) if c.summary.is_some() => summarized = true,
                Event::System(s) if s.origin == SystemOrigin::Notice => {
                    rewound &= s.text != FILES_REWOUND;
                    summarized &= s.text != PLAN_MODE_ON;
                }
                _ => {}
            }
        }
        if summarized && crate::mode::mode_of(&self.events) == Mode::Plan {
            out.push(PLAN_MODE_ON.to_owned());
        }
        if rewound {
            out.push(FILES_REWOUND.to_owned());
        }
        out
    }

    /// The most characters of the open-items block and the stale notice
    /// on this session's profile and model; 0 in a helper, which keeps
    /// neither (AGT-12.4).
    pub(crate) fn open_items_chars(&self) -> usize {
        let cfg = &self.cfg;
        if cfg.preset.class == SessionClass::Delegated {
            return 0;
        }
        let model = &cfg.preset.model.id;
        let offer = harness_core::offer::offer(cfg.profile.as_ref(), model, cfg.calls_tools);
        offer.open_items_chars
    }

    /// The stale list notice, when the list has open items and has not
    /// been called for [`STALE_STEPS`] reply steps. Never in a helper.
    fn stale_list(&self) -> Option<String> {
        let chars = self.open_items_chars();
        if chars == 0 {
            return None;
        }
        if lists::steps_since_list_call(&self.events) < STALE_STEPS {
            return None;
        }
        let room = chars.checked_sub(STALE_LIST.chars().count() + 1)?;
        let block = lists::open_items(&self.events, room)?;
        Some(format!("{STALE_LIST}\n{block}"))
    }
}
