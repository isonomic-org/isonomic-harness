// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What later events of a log decide about earlier ones, and the small
//! readings of events both passes share.

use super::*;

/// What later events decide about earlier ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Globals {
    /// Turns that ended rejected or refused, fresh turns that ended, and
    /// a skipped turn.
    pub dropped: BTreeSet<TurnId>,
    /// Turns marked fresh: once ended, later requests leave them out.
    pub fresh: BTreeSet<TurnId>,
    /// Turns a summary or the fixed note stands for.
    pub summarized: BTreeSet<TurnId>,
    /// The newest summary a model wrote.
    pub summary: Option<String>,
    /// Turns were left out behind the fixed note since that summary.
    pub note: bool,
    /// The turns whose typed text that summary carries.
    pub carry: Vec<TurnId>,
    /// The carried part's text, set by [`Globals::carried_from`].
    pub carried: Option<String>,
    /// Trimmed results, by call: head and tail bytes.
    pub trims: BTreeMap<CallId, (u64, u64)>,
    /// The `system(context)` whose memory goes to the model.
    pub newest_memory: Option<Seq>,
    /// Turns a capture started: their text is what was heard.
    pub captured: BTreeSet<TurnId>,
}

impl Globals {
    /// The first pass over `events`; `skip` leaves out one turn.
    pub fn of(
        events: &[SessionEvent],
        skip: Option<&TurnId>,
        purposes: &BTreeMap<StepId, Purpose>,
    ) -> Self {
        let mut g = Globals::default();
        for e in events {
            g.take(e);
        }
        if let Some(t) = skip {
            g.dropped.insert(t.clone());
        }
        g.newest_memory = g.newest(events, purposes);
        g.carried_from(events);
        g
    }

    /// Sets the carried part's text from the `user` events of `events`.
    pub fn carried_from(&mut self, events: &[SessionEvent]) {
        self.carried = crate::history::carried_text(events, &self.carry);
    }

    /// The parts of the summary message: the newest model-written summary
    /// behind its lead, the fixed note, the carried text.
    pub fn summary_parts(&self) -> Vec<Part> {
        let lead = self.summary.as_deref().map(summary_text);
        let texts = lead
            .into_iter()
            .chain(self.note.then(|| NOT_SHOWN.to_owned()));
        let texts = texts.chain(self.carried.clone());
        texts.map(|text| Part::Summary { text }).collect()
    }

    /// Takes one event of the first pass (not the memory block).
    pub fn take(&mut self, e: &SessionEvent) {
        let fresh = e.turn.as_ref().is_some_and(|t| self.fresh.contains(t));
        match &e.event {
            Event::TurnEnd(t) if ends_dropped(t) || fresh => {
                self.dropped.extend(e.turn.clone());
            }
            Event::Compacted(c) => self.compacted(c),
            Event::TurnStart(t) => {
                if crate::history::outside::is_capture(&t.cause) {
                    self.captured.extend(e.turn.clone());
                }
                if t.fresh {
                    self.fresh.extend(e.turn.clone());
                }
            }
            _ => {}
        }
    }

    /// A capture turn's text goes to the model as outside content: what
    /// other people said, and the computer's sound, is data.
    pub fn frame_heard(&self, turn: Option<&TurnId>, content: &mut [Part]) {
        if !turn.is_some_and(|t| self.captured.contains(t)) {
            return;
        }
        for p in content {
            if let Part::Text { text } = p {
                *text = harness_core::frame::frame("transcript", text);
            }
        }
    }

    /// Takes a `compacted` event.
    pub fn compacted(&mut self, c: &Compacted) {
        for t in &c.trimmed {
            self.trims
                .insert(t.call.clone(), (t.head_bytes, t.tail_bytes));
        }
        if let Some(s) = &c.summary {
            self.summarized.extend(s.turns.iter().cloned());
            self.note = s.text == NOT_SHOWN;
            if !self.note {
                self.summary = Some(s.text.clone());
                self.carry = s.carry.clone();
            }
        }
    }

    /// Whether events of `turn` reach the messages.
    pub fn kept(&self, turn: Option<&TurnId>) -> bool {
        turn.is_none_or(|t| !self.dropped.contains(t) && !self.summarized.contains(t))
    }

    /// Whether `e` is a memory block the model may be given: a kept
    /// `system(context)` with memory, outside side steps.
    pub fn memory_block(&self, e: &SessionEvent, purposes: &BTreeMap<StepId, Purpose>) -> bool {
        self.kept(e.turn.as_ref())
            && in_reply(e, purposes)
            && matches!(&e.event,
                Event::System(s) if s.origin == SystemOrigin::Context && !s.memory.is_empty())
    }

    /// The seq of the newest memory block of `events` under these sets.
    pub fn newest(
        &self,
        events: &[SessionEvent],
        purposes: &BTreeMap<StepId, Purpose>,
    ) -> Option<Seq> {
        let mut blocks = events.iter().filter(|e| self.memory_block(e, purposes));
        blocks.next_back().map(|e| e.seq)
    }
}

/// A turn end that takes the turn out of history.
pub(crate) fn ends_dropped(t: &TurnEnd) -> bool {
    matches!(t.stop, TurnStop::Rejected | TurnStop::Refused)
}

/// The purpose of every step of `events`.
pub(crate) fn purposes(events: &[SessionEvent]) -> BTreeMap<StepId, Purpose> {
    events
        .iter()
        .filter_map(|e| match (&e.event, &e.step) {
            (Event::StepStart(s), Some(id)) => Some((id.clone(), s.purpose.clone())),
            _ => None,
        })
        .collect()
}

/// An event outside any step, or in a reply step.
pub(crate) fn in_reply(e: &SessionEvent, purposes: &BTreeMap<StepId, Purpose>) -> bool {
    e.step
        .as_ref()
        .is_none_or(|s| purposes.get(s) == Some(&Purpose::Reply))
}

/// The text blocks of `blocks`, joined by a newline.
pub(crate) fn texts(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A notice of a turn as the model reads it, where it stands in the log:
/// the wrap-up notice as a context part, its text alone (as the logs
/// before revision 10 hold it); any other as `[Notice] <text>`.
pub(crate) fn notice_part(e: &SessionEvent, s: &System) -> Option<Part> {
    if s.origin != SystemOrigin::Notice || e.turn.is_none() {
        return None;
    }
    let text = s.text.clone();
    Some(match text == harness_core::runtime::WRAP_UP_NOTICE {
        true => Part::Context { text },
        false => Part::Text {
            text: format!("[Notice] {text}"),
        },
    })
}
