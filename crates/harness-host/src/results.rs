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
use std::sync::atomic::AtomicUsize;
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
        let room = reserve(&slot.step_bytes, |used| match o.step_result_bytes {
            Some(budget) => allowance(cap, budget, used),
            None => cap,
        });
        let done = self.cut(slot, call, limits.keeps, done, room).await;
        let bytes = match &done.truncated {
            Some(t) => (t.head_bytes + t.tail_bytes) as usize,
            None => content_bytes(&done),
        };
        settle(&slot.step_bytes, room, bytes);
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
        let tool = crate::allows::tool_of(lock(&slot.lp).events(), call);
        let ask = tool.is_some_and(|t| harness_core::ask::ask_spec(&t).is_some());
        Limits {
            kit: false,
            keeps: !ask,
        }
    }
}

/// Take the room `room_at(used)` gives out of the step's bytes in one
/// step, so results that end at once never share the same room.
fn reserve(step: &AtomicUsize, room_at: impl Fn(usize) -> usize) -> usize {
    let used = update(step, |used| used.saturating_add(room_at(used)));
    room_at(used)
}

/// The result took `bytes` of the `room` it reserved: the rest goes back
/// (never below 0, the step's count being reset at a new step).
fn settle(step: &AtomicUsize, room: usize, bytes: usize) {
    update(step, |used| used.saturating_sub(room).saturating_add(bytes));
}

/// Set `a` to `f` of its value at once; the value it had.
fn update(a: &AtomicUsize, f: impl Fn(usize) -> usize) -> usize {
    let mut old = a.load(SeqCst);
    loop {
        match a.compare_exchange_weak(old, f(old), SeqCst, SeqCst) {
            Ok(was) => return was,
            Err(now) => old = now,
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

#[cfg(test)]
mod tests {
    use super::*;
    use harness_core::offer::bytes::RESULT_FLOOR;

    /// Results that end at once each reserve before the next reads the
    /// count: together they stay within the budget and one floor each
    /// past it, never the whole cap each.
    #[test]
    fn parallel_results_share_the_step_budget() {
        let (cap, budget) = (64 * 1024, 100 * 1024);
        let step = AtomicUsize::new(0);
        let rooms: Vec<usize> = std::thread::scope(|s| {
            let all: Vec<_> = (0..8)
                .map(|_| s.spawn(|| reserve(&step, |used| allowance(cap, budget, used))))
                .collect();
            all.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let total: usize = rooms.iter().sum();
        assert!(total <= budget + 8 * RESULT_FLOOR, "{total}");
        assert_eq!(step.load(SeqCst), total);
        // Each took its whole room but the first, which used 10 bytes.
        settle(&step, rooms[0], 10);
        assert_eq!(step.load(SeqCst), total - rooms[0] + 10);
        // A count reset between reserve and settle stays at 0 or above.
        step.store(0, SeqCst);
        settle(&step, rooms[1], 0);
        assert_eq!(step.load(SeqCst), 0);
    }
}
