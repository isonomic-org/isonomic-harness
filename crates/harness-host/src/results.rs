// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A result before the loop takes it (`docs/tools.md`): cut to what it may
//! take of the step's shared bytes, and, for a tool whose results are
//! kept, kept whole so `result_read` can read the rest. A kept text never
//! enters the log.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::offer::bytes::allowance;
use harness_core::offer::offer;
use harness_core::*;
use harness_tools::{kept_text, limit_kept, limit_output, ToolDone, ToolOutput};
use std::sync::atomic::Ordering::SeqCst;

/// How a result is limited.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// The tool is a kit's: the session's result cap applies.
    pub kit: bool,
    /// A cut result is kept for `result_read`.
    pub keeps: bool,
}

impl Inner {
    /// `output` of `call`, cut to its allowance of the step's bytes and,
    /// when kept, kept whole first.
    pub(crate) async fn fit_result(
        &self,
        slot: &Slot,
        call: &CallId,
        limits: Limits,
        output: ToolOutput,
    ) -> ToolOutput {
        let ToolOutput::Done(done) = output else {
            return output;
        };
        let cfg = &slot.cfg;
        let mut cap = cfg.max_tool_output;
        if let (true, Some(c)) = (limits.kit, slot.result_cap) {
            cap = cap.min(c);
        }
        let model = &cfg.preset.model.id;
        let o = offer(
            cfg.profile.as_ref(),
            model,
            self.deps.model.caps(model).tools,
        );
        let used = slot.step_bytes.load(SeqCst);
        let room = match o.step_result_bytes {
            Some(budget) => allowance(cap, budget, used),
            None => cap,
        };
        let done = self.cut(slot, call, limits.keeps, done, room).await;
        let bytes = match &done.truncated {
            Some(t) => (t.head_bytes + t.tail_bytes) as usize,
            None => content_bytes(&done),
        };
        slot.step_bytes.fetch_add(bytes, SeqCst);
        ToolOutput::Done(done)
    }

    /// The cut at `room`, keeping the whole text first when it is kept.
    async fn cut(
        &self,
        slot: &Slot,
        call: &CallId,
        keeps: bool,
        done: ToolDone,
        room: usize,
    ) -> ToolDone {
        let cut = limit_output(done.clone(), room);
        if cut.truncated.is_none() || !keeps {
            return cut;
        }
        let Some(text) = kept_text(&done) else {
            return cut;
        };
        match self.deps.results.put(&slot.id, call, &text).await {
            Ok(_) => limit_kept(done, room, call),
            Err(_) => cut,
        }
    }

    /// Whether a client call's results are kept: any client tool's but an
    /// ask's, by the tool its logged call names.
    pub(crate) fn client_limits(&self, slot: &Slot, call: &CallId) -> Limits {
        let lp = lock(&slot.lp);
        let tool = lp.events().iter().rev().find_map(|e| match &e.event {
            Event::ToolCall(c) if &c.call == call => Some(c.tool.clone()),
            _ => None,
        });
        let ask = tool.is_some_and(|t| harness_core::ask::ask_spec(&t).is_some());
        Limits {
            kit: false,
            keeps: !ask,
        }
    }
}

/// The bytes of a result's content blocks, as recorded.
fn content_bytes(done: &ToolDone) -> usize {
    done.content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.len(),
            other => harness_log::json_len(other),
        })
        .sum()
}
