// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The model history kept in step with the log.
//!
//! A [`HistoryView`] takes each event as the loop writes it and keeps the
//! messages a reply request holds, with their token twelfths, so a step's
//! request and its estimate cost the same on a long thread as on a short
//! one. Its requests equal [`crate::request_for`] byte for byte: both are
//! built by the same two passes (`view/live.rs`), and the view starts its
//! messages again only when a later event reaches back into earlier ones
//! (a `compacted` event, a turn that ended rejected or refused, a newer
//! memory block).

use crate::history::HistoryError;
use crate::tokens::{system_twelfths, tool_twelfths, Rate};
use harness_core::*;
use live::{Globals, Live};

pub use anchor::Anchor;
pub use derived::overflows;
pub use numbers::{TrimCandidate, Weigh};
pub use prefix::{PrefixReason, PrefixReport, CACHE_KEY_MAX};
use std::collections::{BTreeMap, BTreeSet};

mod anchor;
mod apply;
mod derived;
pub(crate) mod live;
mod numbers;
mod prefix;
mod request;

/// Settings of a view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewOptions {
    /// How plain characters are counted for the session's model.
    pub rate: Rate,
    /// The model's context size, when known: a reported input count above
    /// it is not believed.
    pub context_tokens: Option<u64>,
}

/// The view. One per loaded session. Not `Clone`.
#[derive(Debug)]
pub struct HistoryView {
    options: ViewOptions,
    /// The events history reads, in log order.
    log: Vec<SessionEvent>,
    purposes: BTreeMap<StepId, Purpose>,
    globals: Globals,
    live: Live,
    system: String,
    system_twelfths: u64,
    tools: Option<Vec<ToolSpec>>,
    tools_twelfths: u64,
    /// Turns that ended, rejected and refused ones left out, in end order.
    done: Vec<TurnId>,
    done_set: BTreeSet<TurnId>,
    /// The newest turn: its id, whether it continues a reply, and
    /// whether a reply step started in it.
    newest_turn: Option<(TurnId, bool, bool)>,
    /// The newest reply step and its turn.
    last_reply: Option<(Option<TurnId>, StepId)>,
    /// The newest `step.start`.
    start: Option<Mark>,
    /// Events taken that history reads.
    version: u64,
    last: Option<(SessionId, Seq)>,
    /// Steps seen in events before their `step.start`.
    orphans: BTreeSet<StepId>,
    damaged: bool,
    held: Option<anchor::Held>,
    pending: Option<anchor::Pending>,
    /// The session the view was made for.
    session: SessionId,
    /// Whether the session's start asked for outside content framed.
    framed: bool,
    /// What the history holds outside results: a capture's turn, a screen.
    outside: crate::history::outside::Held,
    /// The session of the newest event, and whether it compacted.
    own: Option<SessionId>,
    compacted_here: bool,
    /// The cache key's session: the first, until a session compacts.
    key: Option<SessionId>,
    /// The model of the newest reply step.
    reply_model: Option<String>,
    marks: prefix::Marks,
    built: Option<prefix::Built>,
    strikes: derived::Strikes,
    /// Attempts that overflowed the context, capped at 2.
    overflows: u32,
    /// The open turn marked fresh and the index of its `turn.start` in
    /// `log`: its requests hold that turn only.
    fresh: Option<(TurnId, usize)>,
}

/// Where the newest `step.start` stands.
#[derive(Clone, Debug)]
struct Mark {
    step: StepId,
    index: usize,
    version: u64,
    prefill: bool,
}

impl HistoryView {
    /// An empty view for a session with no events yet.
    pub fn new(session: SessionId, options: ViewOptions) -> Self {
        let rate = options.rate;
        HistoryView {
            options,
            log: Vec::new(),
            purposes: BTreeMap::new(),
            globals: Globals::default(),
            live: Live::new(Some(rate)),
            system: String::new(),
            system_twelfths: 0,
            tools: None,
            tools_twelfths: 0,
            done: Vec::new(),
            done_set: BTreeSet::new(),
            newest_turn: None,
            last_reply: None,
            start: None,
            version: 0,
            last: None,
            orphans: BTreeSet::new(),
            damaged: false,
            held: None,
            pending: None,
            session,
            framed: false,
            outside: Default::default(),
            own: None,
            compacted_here: false,
            key: None,
            reply_model: None,
            marks: prefix::Marks::default(),
            built: None,
            strikes: derived::Strikes::default(),
            overflows: 0,
            fresh: None,
        }
    }

    /// A view of `events`: the resolved history of the session (for a
    /// fork, the parent's events through the fork point, then the
    /// child's). One pass. `Err` only for a log `request_for` would also
    /// refuse; no such log exists today, so it is always `Ok`.
    pub fn from_log(events: &[SessionEvent], options: ViewOptions) -> Result<Self, HistoryError> {
        let session = events
            .last()
            .map(|e| e.session.clone())
            .unwrap_or_else(|| SessionId::from(""));
        let mut view = HistoryView::new(session, options);
        for e in events {
            view.apply(e);
        }
        Ok(view)
    }

    /// True after `apply` met an event it could not place: one whose seq
    /// does not follow the one before in its session. The loop then
    /// rebuilds the view with `from_log`.
    pub fn damaged(&self) -> bool {
        self.damaged
    }

    /// The seq of the last event taken (0 before any).
    pub fn last_seq(&self) -> Seq {
        self.last.as_ref().map_or(0, |(_, seq)| *seq)
    }

    /// The settings the view counts with.
    pub fn options(&self) -> &ViewOptions {
        &self.options
    }

    /// The current system text ("" before any).
    pub fn system(&self) -> &str {
        &self.system
    }

    /// The tool list of the last reply `step.start` that carried one.
    pub fn tools(&self) -> &[ToolSpec] {
        self.tools.as_deref().unwrap_or_default()
    }

    /// The same, `None` when no reply step carried a tool list yet.
    pub fn last_tools(&self) -> Option<&[ToolSpec]> {
        self.tools.as_deref()
    }

    /// Completed turns in end order, rejected and refused ones left out,
    /// summarised ones included.
    pub fn done_turns(&self) -> &[TurnId] {
        &self.done
    }

    /// True when `turn` is summarised or behind the fixed note.
    pub fn is_summarized(&self, turn: &TurnId) -> bool {
        self.globals.summarized.contains(turn)
    }

    fn set_system(&mut self, text: &str) {
        self.system = text.to_owned();
        self.system_twelfths = system_twelfths(text, self.options.rate);
    }

    fn set_tools(&mut self, tools: &[ToolSpec]) {
        let rate = self.options.rate;
        self.tools_twelfths = tools.iter().map(|t| tool_twelfths(t, rate)).sum();
        self.tools = Some(tools.to_vec());
    }
}
