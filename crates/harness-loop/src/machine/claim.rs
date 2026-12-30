// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opening turns: claiming the next queued message, and continue.

use crate::machine::Turn;
use crate::*;

impl Session {
    /// Claim the next queued message. A turn that ends as it starts (its
    /// first step refused) claims the next one again from `end_turn`; that
    /// claim is taken here, in a loop, not from inside the one before, so
    /// the stack does not grow with the messages waiting.
    pub(crate) fn claim(&mut self) {
        self.apply_pending_tools();
        if self.claiming {
            self.claim_again = true;
            return;
        }
        self.claiming = true;
        loop {
            self.claim_again = false;
            self.claim_one();
            if !self.claim_again {
                break;
            }
        }
        self.claiming = false;
    }

    fn claim_one(&mut self) {
        let Some((content, context, memory, mark)) = self.inbox.pop_front() else {
            self.out.push(Output::Idle);
            return;
        };
        let id = TurnId::new(self.next_id("trn"));
        self.turn = Some(Turn::open(id.clone(), self.now, None));
        // A helper takes no input from a caller: its turns are its task.
        let cause = match (&mark, &self.cfg.preset.class) {
            (Some(_), _) => Cause::Capture,
            (None, SessionClass::Delegated) => Cause::Delegate,
            (None, _) => Cause::User,
        };
        let (capture, fresh) = mark.map_or((None, false), |(c, fresh)| (Some(c), fresh));
        // A dictation's clean-up turn: no tools, no reasoning (DIC-25.4).
        self.cleanup = capture.clone().filter(|c| self.polishing(c));
        self.emit(
            None,
            Event::TurnStart(TurnStart {
                cause,
                wake: None,
                capture,
                fresh,
            }),
        );
        self.emit(
            None,
            Event::User(User {
                content: content.clone(),
            }),
        );
        self.emit_context(context, memory);
        let info = StepInfo {
            turn: id,
            purpose: Purpose::Reply,
            first: true,
            input: content,
        };
        if let Link::Deny(reason) = self.link_pre_step(&info) {
            return self.end_turn(TurnStop::Rejected, Some(reason), None, None);
        }
        self.reply_step();
    }

    pub(crate) fn continue_turn(&mut self) {
        if self.turn.is_some() {
            self.out.push(Output::Refused(Refusal::Busy));
            return;
        }
        // A turn a restart cut off goes on from its history even with no
        // partial reply to extend (AGT-24.3).
        let cut = self.events.iter().rev().find_map(|e| match &e.event {
            Event::TurnEnd(t) => Some(t.stop == TurnStop::Interrupted),
            _ => None,
        });
        let from = match self.continuable() {
            Ok(seq) => Ok(Some(seq)),
            Err(_) if cut == Some(true) => Ok(None),
            Err(reason) => Err(reason),
        };
        match from {
            Err(reason) => self
                .out
                .push(Output::Refused(Refusal::ContinueRefused(reason.into()))),
            Ok(seq) => {
                let id = TurnId::new(self.next_id("trn"));
                self.turn = Some(Turn::open(id, self.now, seq));
                self.emit(
                    None,
                    Event::TurnStart(TurnStart {
                        cause: Cause::Continue,
                        wake: None,
                        capture: None,
                        fresh: false,
                    }),
                );
                self.reply_step();
            }
        }
    }

    /// The sealed partial reply that continue would extend.
    fn continuable(&self) -> Result<Seq, &'static str> {
        let last_turn = self.events.iter().rev().find_map(|e| match &e.event {
            Event::TurnEnd(t) => Some((e.turn.clone(), t)),
            _ => None,
        });
        let Some((turn, end)) = last_turn else {
            return Err("There is no reply to continue.");
        };
        if end.stop == TurnStop::Refused {
            return Err("A refusal cannot be continued.");
        }
        let code = end.error.as_ref().map(|e| e.code.as_str());
        if code == Some(runtime::errors::LOOP_REPEATED_TEXT) {
            return Err("The reply was stopped because it repeated itself.");
        }
        // Title and summary steps run inside the turn but are not its reply.
        let aside: Vec<&StepId> = self
            .events
            .iter()
            .filter(|e| e.turn == turn)
            .filter_map(|e| match &e.event {
                Event::StepStart(s) if s.purpose != Purpose::Reply => e.step.as_ref(),
                _ => None,
            })
            .collect();
        let mut sealed = None;
        for e in self.events.iter().rev() {
            if e.turn != turn || e.step.as_ref().is_some_and(|s| aside.contains(&s)) {
                continue;
            }
            match &e.event {
                Event::ToolCall(_) | Event::ToolResult(_) => {
                    return Err("The reply ended with tool calls.");
                }
                Event::Assistant(a) if sealed.is_none() => {
                    if !(a.stop.sealed() || a.stop == StopReason::MaxTokens) {
                        return Err("There is no partial reply to continue.");
                    }
                    sealed = Some(e.seq);
                }
                Event::StepStart(s) if sealed.is_some() && s.purpose == Purpose::Reply => break,
                _ => {}
            }
        }
        sealed.ok_or("There is no partial reply to continue.")
    }
}
