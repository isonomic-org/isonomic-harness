// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls on the live channel: a call's id is minted at its first input
//! fragment, so a show or ask call's input streams as `tool_input` deltas
//! that name the id the call is then recorded with; a running tool's
//! output streams as `tool_output` deltas. Nothing is recorded from
//! either, and nothing acts on them: the recorded call and its result are
//! the truth (`docs/display.md`).

use crate::machine::{Phase, Session};
use crate::tools::State;
use crate::*;

impl Session {
    /// Whether a call to `tool` streams its input: a show or an ask the
    /// session offers.
    fn streams(&self, tool: &str) -> bool {
        self.offered_tools()
            .iter()
            .any(|t| t.name == tool && (t.kind == ToolKind::Display || crate::ask::is_ask(t)))
    }

    /// A fragment of the running step's call number `index`.
    pub(crate) fn tool_fragment(&mut self, index: u32, tool: String, text: String) {
        let streams = self.streams(&tool);
        let known = match self.turn.as_ref().map(|t| &t.phase) {
            Some(Phase::Model(step)) => step
                .early
                .iter()
                .find(|(n, t, _)| *n == index && *t == tool)
                .map(|(_, _, id)| id.clone()),
            _ => return,
        };
        let id = match known {
            Some(id) => id,
            None => {
                let id = CallId::new(self.next_id("cal"));
                if let Some(Phase::Model(step)) = self.turn.as_mut().map(|t| &mut t.phase) {
                    step.early.retain(|(n, _, _)| *n != index);
                    step.early.push((index, tool.clone(), id.clone()));
                }
                id
            }
        };
        if !streams || text.is_empty() {
            return;
        }
        let (session, after) = (self.id.clone(), self.seq);
        let Some(t) = self.turn.as_ref() else { return };
        let Phase::Model(step) = &t.phase else { return };
        let d = LiveDelta {
            session,
            turn: t.id.clone(),
            step: step.id.clone(),
            after_seq: after,
            block: index,
            kind: DeltaKind::ToolInput,
            text,
            call: Some(id),
            tool: Some(tool),
        };
        self.out.push(Output::Delta(d));
    }

    /// The id for the step's call number `index` to `tool`: the one its
    /// first fragment minted, or a new one.
    pub(crate) fn call_id(
        &mut self,
        early: &[(u32, String, CallId)],
        index: usize,
        tool: &str,
    ) -> CallId {
        let found = early
            .iter()
            .find(|(n, t, _)| *n as usize == index && t == tool);
        match found {
            Some((_, _, id)) => id.clone(),
            None => CallId::new(self.next_id("cal")),
        }
    }

    /// Output of a running call, for the live channel.
    pub(crate) fn tool_progress(&mut self, id: CallId, text: String) {
        let (session, after) = (self.id.clone(), self.seq);
        let found = self.calls_mut().and_then(|c| {
            let index = c.order().iter().position(|x| *x == id)?;
            let x = c.calls.get(&id).filter(|x| x.state == State::Running)?;
            Some((c.step.clone(), index as u32, x.record.tool.clone()))
        });
        let (Some((step, index, tool)), Some(turn)) = (found, self.turn.as_ref()) else {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        };
        if text.is_empty() {
            return;
        }
        let d = LiveDelta {
            session,
            turn: turn.id.clone(),
            step,
            after_seq: after,
            block: index,
            kind: DeltaKind::ToolOutput,
            text,
            call: Some(id),
            tool: Some(tool),
        };
        self.out.push(Output::Delta(d));
    }
}

/// Count a recorded call before the resume counts it: an id minted early
/// and never recorded leaves a gap, so the next id comes after the
/// highest recorded, not after the number recorded.
pub(crate) fn seen(counters: &mut std::collections::BTreeMap<&'static str, u32>, call: &CallId) {
    let n: u32 = (call.as_str().rsplit('_').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let c = counters.entry("cal").or_default();
    *c = (*c).max(n.saturating_sub(1));
}
