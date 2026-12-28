// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Taking one event: what it changes in the view, and the rare events
//! after which the messages are built again from the view's own log.

use super::live::{ends_dropped, Globals, Live};
use super::{HistoryView, Mark};
use harness_core::*;

/// Whether history reads events of this type.
fn read_by_history(e: &Event) -> bool {
    matches!(
        e,
        Event::System(_)
            | Event::User(_)
            | Event::Assistant(_)
            | Event::ToolCall(_)
            | Event::ToolResult(_)
            | Event::StepStart(_)
            | Event::StepEnd(_)
            | Event::TurnStart(_)
            | Event::TurnEnd(_)
            | Event::Compacted(_)
            | Event::ProcessEnded(_)
            | Event::ProcessStopped(_)
    )
}

impl HistoryView {
    /// Takes one event, in seq order. Events that history ignores change
    /// nothing. Never fails: an event out of order is ignored and sets
    /// `damaged()`.
    pub fn apply(&mut self, event: &SessionEvent) {
        if let Some((session, seq)) = &self.last {
            if session == &event.session && event.seq <= *seq {
                self.damaged = true;
                return;
            }
        }
        self.last = Some((event.session.clone(), event.seq));
        if let Event::SessionStart(s) = &event.event {
            self.framed = s.outside_frame;
            self.live.set_frame(s.outside_frame);
            // A request built from the log alone (a summary or title
            // step) reads the framing from it.
            self.log.push(event.clone());
        }
        self.outside.see(&event.event);
        self.track_session(event);
        self.count_overflow(event);
        if !read_by_history(&event.event) {
            return;
        }
        self.version += 1;
        self.strikes.take(event);
        self.log.push(event.clone());
        self.anchor_before(event);
        let again = self.note(event);
        if let Some(step) = &event.step {
            if !self.purposes.contains_key(step) {
                self.orphans.insert(step.clone());
            }
        }
        if again {
            self.rebuild();
        } else {
            self.live.push(event, &self.globals, &self.purposes);
        }
        self.anchor_after(event);
    }

    /// What `event` changes before its messages; true when the messages
    /// must be built again.
    fn note(&mut self, event: &SessionEvent) -> bool {
        match &event.event {
            Event::StepStart(s) => {
                let mut again = false;
                if let Some(id) = &event.step {
                    again = self.orphans.remove(id);
                    self.purposes.insert(id.clone(), s.purpose.clone());
                }
                let reply = s.purpose == Purpose::Reply;
                if reply {
                    if let Some(tools) = &s.tools {
                        self.set_tools(tools);
                    }
                    self.reply_model = Some(s.model.clone());
                }
                let prefill = match &mut self.newest_turn {
                    Some((turn, cont, replied)) if event.turn.as_ref() == Some(turn) => {
                        let prefill = *cont && !*replied;
                        *replied |= reply;
                        prefill
                    }
                    _ => false,
                };
                if let Some(step) = &event.step {
                    if reply {
                        self.last_reply = Some((event.turn.clone(), step.clone()));
                    }
                    self.start = Some(Mark {
                        step: step.clone(),
                        index: self.log.len() - 1,
                        version: self.version,
                        prefill,
                    });
                }
                again
            }
            Event::TurnStart(t) => {
                self.globals.take(event);
                if let Some(turn) = &event.turn {
                    let cont = t.cause == Cause::Continue;
                    self.newest_turn = Some((turn.clone(), cont, false));
                }
                // A fresh turn's requests start at its `turn.start`: the
                // turns before it leave them.
                let fresh = event.turn.clone().filter(|_| t.fresh);
                self.marks.dropped += u64::from(fresh.is_some());
                let again = fresh.is_some() || self.fresh.is_some();
                self.fresh = fresh.map(|turn| (turn, self.log.len() - 1));
                again
            }
            Event::System(s) if s.origin == SystemOrigin::Preset => {
                self.set_system(&s.text);
                false
            }
            Event::System(_) if self.globals.memory_block(event, &self.purposes) => {
                // The older block's memory leaves the messages.
                let older = self.globals.newest_memory.replace(event.seq);
                self.marks.memory += u64::from(older.is_some());
                older.is_some()
            }
            Event::TurnEnd(t) => {
                // A fresh turn that ended leaves later requests, which read
                // the history before it again.
                let fresh = self.fresh.take().is_some();
                if ends_dropped(t) || fresh {
                    self.globals.dropped.extend(event.turn.clone());
                    self.marks.dropped += 1;
                    return true;
                }
                if let Some(turn) = &event.turn {
                    if self.done_set.insert(turn.clone()) {
                        self.done.push(turn.clone());
                    }
                }
                false
            }
            Event::Compacted(c) => {
                self.globals.compacted(c);
                self.marks.compactions += 1;
                true
            }
            _ => false,
        }
    }

    /// Builds the messages again from the view's log.
    pub(super) fn rebuild(&mut self) {
        let from = self.fresh.as_ref().map_or(0, |(_, i)| *i);
        let log = &self.log[from..];
        self.globals = Globals::of(log, None, &self.purposes);
        let mut live = Live::new(Some(self.options.rate));
        live.set_frame(self.framed);
        live.cache = std::mem::take(&mut self.live.cache);
        for e in log {
            live.push(e, &self.globals, &self.purposes);
        }
        self.live = live;
        self.anchor_rebuilt();
    }
}
