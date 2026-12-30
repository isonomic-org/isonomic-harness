// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! memory-context and memory-forget: the memory block of the current
//! tools, by reference.
//!
//! Each starts with an earlier session that saved the entries, so every
//! reference traces to its write.
//!
//! memory-context: the session's first context record places a block of
//! two entries. Turn 2 saves a preference; the save causes no new block,
//! so the first record is the only one that carries references.
//!
//! memory-forget: a block of `m_3` and `m_4`. Turn 1 searches memory
//! and the result lists both as references; turn 2 forgets `m_3`.
//! Replayed with `m_3` gone, its block line reads `[memory deleted]`.

use super::build::*;
use crate::recorder::{Ctx, Recorder};
use harness_core::kits::memory::memory_spec;
use harness_core::memory::MemoryLayout;
use harness_core::*;

/// A reference of the fixtures: revision 1 of `id`, with a fixed hash.
pub fn entry(id: &str, digit: char) -> MemoryRef {
    MemoryRef {
        id: MemoryId::from(id),
        revision: 1,
        hash: std::iter::repeat_n(digit, 64).collect(),
    }
}

/// The texts of the entries, as a resolver holds them.
pub const TEXTS: [(&str, &str); 4] = [
    ("m_1", "Lives in Porto."),
    ("m_2", "Prefers metric units."),
    ("m_3", "Has two cats."),
    ("m_4", "Plays chess on Sundays."),
];

const PROMPT: &str = "You are a helpful assistant.";

fn spec(name: &str) -> ToolSpec {
    memory_spec(name).unwrap_or_else(|| panic!("{name} is a memory tool"))
}

/// The memory tools the reading session offers.
const OFFERED: [&str; 3] = ["memory_forget", "memory_search", "memory_write"];
/// The earlier session's app may only save.
const SAVES: [&str; 1] = ["memory_write"];

/// The tool list of a reply step of `s`: `tools` on the session's first
/// step and none after, as the loop writes an unchanged list.
fn offered(r: &Recorder, s: &Ctx, tools: &[&str]) -> Option<Vec<ToolSpec>> {
    let listed = r.events.iter().any(|e| {
        e.session == s.session && matches!(&e.event, Event::StepStart(x) if x.tools.is_some())
    });
    (!listed).then(|| tools.iter().copied().map(spec).collect())
}

/// A turn's opening: the message, the context record (the block when
/// `block` names references) and a reply step, memory used.
fn open(r: &mut Recorder, s: &mut Ctx, says: &str, block: &[MemoryRef], tools: &[&str]) -> Seq {
    r.turn(s, Cause::User, None);
    r.user(s, says);
    let seq = r.events.last().map(|e| e.seq).unwrap_or_default();
    r.context(s, None);
    if let Some(Event::System(sys)) = r.events.last_mut().map(|e| &mut e.event) {
        sys.memory = block.to_vec();
        sys.memory_policy = Some(MemoryPolicy::Used);
        let layout = MemoryLayout {
            entries: block.len() as u32,
            more: 0,
            notes: 0,
            bytes: 120,
        };
        sys.memory_layout = (!block.is_empty()).then_some(layout);
    }
    let listed = offered(r, s, tools);
    r.step(s, Purpose::Reply, listed);
    if let Some(Event::StepStart(ss)) = r.events.last_mut().map(|e| &mut e.event) {
        ss.memory_policy = Some(MemoryPolicy::Used);
    }
    seq
}

fn answer(r: &mut Recorder, s: &mut Ctx, said: &str) {
    r.reply(s, text(said), StopReason::End, None);
    r.end_step(s, StepOutcome::Complete);
    r.end_turn(s, TurnStop::Done, None);
}

/// A tool step's end, then the reply step that answers.
fn after_tool(r: &mut Recorder, s: &mut Ctx, said: &str, tools: &[&str]) {
    r.end_step(s, StepOutcome::ToolCalls);
    let listed = offered(r, s, tools);
    r.step(s, Purpose::Reply, listed);
    if let Some(Event::StepStart(ss)) = r.events.last_mut().map(|e| &mut e.event) {
        ss.memory_policy = Some(MemoryPolicy::Used);
    }
    answer(r, s, said);
}

/// An earlier session in which the person had `saves` kept: one turn,
/// one `memory_write` call per entry, each result followed by its
/// `memory` event. Its app may only save, so it lists one tool.
fn seed(r: &mut Recorder, says: &str, saves: &[(MemoryRef, &str, &str)]) {
    let mut s = interactive(r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, PROMPT);
    let said = open(r, &mut s, says, &[], &SAVES);
    r.reply(&mut s, vec![], StopReason::ToolUse, None);
    for (n, (reference, fact, quote)) in saves.iter().enumerate() {
        let id = format!("cal_{:04}", n + 1);
        let input = Value::object([("text", Value::from(*fact)), ("quote", Value::from(*quote))]);
        r.call(&mut s, call(&id, &spec("memory_write"), input, Some(1)));
        let line = format!("Saved {} (user). {} of 64 kept.", reference.id, n + 1);
        r.result(&mut s, result(&id, ToolOutcome::Ok, text(&line)), 30);
        let event = MemoryEvent {
            op: MemoryOp::Created,
            reference: reference.clone(),
            scope: MemoryScope::User,
            evidence_seq: Some(said),
        };
        r.emit(&s, Event::Memory(event));
    }
    after_tool(r, &mut s, "Noted.", &SAVES);
    r.advance(60_000);
}

/// memory-context.
pub fn context() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let saves = [
        (entry("m_1", '1'), TEXTS[0].1, "I live in Porto"),
        (entry("m_2", '2'), TEXTS[1].1, "I prefer metric units"),
    ];
    seed(
        &mut r,
        "I live in Porto, and I prefer metric units.",
        &saves,
    );
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, PROMPT);
    let block = [entry("m_1", '1'), entry("m_2", '2')];
    open(&mut r, &mut s, "Hello.", &block, &OFFERED);
    answer(&mut r, &mut s, "Hello! How can I help?");

    r.advance(30_000);
    let says = "I always want answers in short bullet points.";
    let said = open(&mut r, &mut s, says, &[], &OFFERED);
    r.reply(&mut s, vec![], StopReason::ToolUse, None);
    let input = Value::object([
        ("text", Value::from("Wants answers in short bullet points.")),
        (
            "quote",
            Value::from("I always want answers in short bullet points"),
        ),
    ]);
    r.call(&mut s, call("cal_0001", &spec("memory_write"), input, None));
    let saved = text("Saved m_3 (user). 3 of 64 kept.");
    r.result(&mut s, result("cal_0001", ToolOutcome::Ok, saved), 30);
    let event = MemoryEvent {
        op: MemoryOp::Created,
        reference: entry("m_3", '3'),
        scope: MemoryScope::User,
        evidence_seq: Some(said),
    };
    r.emit(&s, Event::Memory(event));
    after_tool(
        &mut r,
        &mut s,
        "Noted: short bullet points from now on.",
        &OFFERED,
    );

    r.advance(30_000);
    open(
        &mut r,
        &mut s,
        "What is the capital of Portugal?",
        &[],
        &OFFERED,
    );
    answer(&mut r, &mut s, "- Lisbon.");
    r.finish()
}

/// memory-forget.
pub fn forget() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let saves = [
        (entry("m_3", '3'), TEXTS[2].1, "I have two cats"),
        (entry("m_4", '4'), TEXTS[3].1, "I play chess on Sundays"),
    ];
    seed(
        &mut r,
        "I have two cats, and I play chess on Sundays.",
        &saves,
    );
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, PROMPT);
    let (m3, m4) = (entry("m_3", '3'), entry("m_4", '4'));
    open(
        &mut r,
        &mut s,
        "What do you know about my pets?",
        &[m3.clone(), m4.clone()],
        &OFFERED,
    );
    r.reply(&mut s, vec![], StopReason::ToolUse, None);
    let input = Value::object([("query", Value::from("cats"))]);
    r.call(
        &mut s,
        call("cal_0001", &spec("memory_search"), input, None),
    );
    let found = vec![
        Block::text("m_3 | user | 2026-11-14 | "),
        Block::MemoryRef(m3.clone()),
        Block::text("\nm_4 | user | 2026-11-14 | "),
        Block::MemoryRef(m4),
    ];
    r.result(&mut s, result("cal_0001", ToolOutcome::Ok, found), 20);
    after_tool(&mut r, &mut s, "You have two cats.", &OFFERED);

    r.advance(30_000);
    open(
        &mut r,
        &mut s,
        "Please forget about my cats.",
        &[],
        &OFFERED,
    );
    r.reply(&mut s, vec![], StopReason::ToolUse, None);
    let input = Value::object([("id", Value::from("m_3"))]);
    r.call(
        &mut s,
        call("cal_0002", &spec("memory_forget"), input, None),
    );
    let done = text("Forgot m_3.");
    r.result(&mut s, result("cal_0002", ToolOutcome::Ok, done), 20);
    let event = MemoryEvent {
        op: MemoryOp::Deleted,
        reference: m3,
        scope: MemoryScope::User,
        evidence_seq: None,
    };
    r.emit(&s, Event::Memory(event));
    after_tool(
        &mut r,
        &mut s,
        "Done: I no longer remember your cats.",
        &OFFERED,
    );
    r.finish()
}
