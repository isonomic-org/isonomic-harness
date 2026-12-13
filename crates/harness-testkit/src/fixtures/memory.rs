// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! memory: a memory saved, used by a later session, then forgotten. The
//! person asks a session to remember something; the model saves it with
//! their words as evidence, the result holds a reference and a `memory`
//! event follows it. A second session's context carries the reference.
//! Back in the first session the person asks to forget it, and a `memory`
//! event records the delete. Replayed from this log, the second session's
//! request has the memory redacted: the log keeps references only.

use super::build::*;
use crate::recorder::{Ctx, Recorder};
use harness_core::*;

/// What the person asks to remember.
pub const SAID: &str = "Please remember that I prefer short answers.";
/// The memory's text, which the log holds only as the write's input.
pub const TEXT: &str = "Prefers short answers.";

/// The memory the session saves.
pub fn reference() -> MemoryRef {
    MemoryRef {
        id: MemoryId::from("mem_0001"),
        revision: 1,
        // SHA-256 over the salt `fixture-salt-0002` and the text.
        hash: "10b0eb1f74d89b174566a0a54290d13780025466f7f50083ede472c5c08d0df4".into(),
    }
}

fn field(kind: &str, description: &str) -> Value {
    Value::object([
        ("type", Value::from(kind)),
        ("description", Value::from(description)),
    ])
}

fn tool(name: &str, description: &str, fields: Vec<(&str, Value)>, required: &[&str]) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: description.into(),
        input_schema: Value::object([
            ("type", Value::from("object")),
            ("properties", Value::object(fields)),
            ("required", Value::from(required.to_vec())),
        ]),
        kind: ToolKind::Engine,
        effects: vec![Effect::ReadsPrivateData],
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

/// The memory tools as the host offers them, by name.
pub fn offered() -> Vec<ToolSpec> {
    vec![
        tool(
            "memory_forget",
            "Forget a memory: delete it with every revision.",
            vec![(
                "memory_id",
                field("string", "The memory's id, like mem_0001"),
            )],
            &["memory_id"],
        ),
        tool(
            "memory_search",
            "Find saved memories by words. Each result shows the memory's id and text.",
            vec![
                ("query", field("string", "Words the memory holds")),
                ("scope", field("string", "user, app or agent")),
                ("limit", field("integer", "The most results")),
            ],
            &["query"],
        ),
        tool(
            "memory_write",
            "Save what the person asked you to remember, with their words as evidence.",
            vec![
                ("text", field("string", "The memory, one short sentence")),
                (
                    "kind",
                    field("string", "fact, preference, instruction or note"),
                ),
                ("scope", field("string", "user (the default), app or agent")),
                (
                    "evidence",
                    field("object", "The seq of the person's message and their words"),
                ),
            ],
            &["text"],
        ),
    ]
}

fn spec(name: &str) -> ToolSpec {
    let found = offered().into_iter().find(|t| t.name == name);
    found.unwrap_or_else(|| panic!("{name} is a memory tool"))
}

/// A turn's opening: the person's message, the context record (with the
/// memory it carries) and a reply step, both recording that memory was
/// used. Returns the message's seq.
fn open(r: &mut Recorder, s: &mut Ctx, says: &str, memory: Vec<MemoryRef>, tools: bool) -> Seq {
    r.turn(s, Cause::User, None);
    r.user(s, says);
    let seq = r.events.last().map(|e| e.seq).unwrap_or_default();
    r.context(s, None);
    if let Some(Event::System(sys)) = r.events.last_mut().map(|e| &mut e.event) {
        sys.memory = memory;
        sys.memory_policy = Some(MemoryPolicy::Used);
    }
    reply_step(r, s, tools.then(offered));
    seq
}

fn reply_step(r: &mut Recorder, s: &mut Ctx, tools: Option<Vec<ToolSpec>>) {
    r.step(s, Purpose::Reply, tools);
    if let Some(Event::StepStart(ss)) = r.events.last_mut().map(|e| &mut e.event) {
        ss.memory_policy = Some(MemoryPolicy::Used);
    }
}

/// The tool call's step ends, and a last step answers.
fn close(r: &mut Recorder, s: &mut Ctx, answer: &str) {
    r.end_step(s, StepOutcome::ToolCalls);
    reply_step(r, s, None);
    r.reply(s, text(answer), StopReason::End, None);
    r.end_step(s, StepOutcome::Complete);
    r.end_turn(s, TurnStop::Done, None);
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let memory = reference();

    // Session A: the person asks to remember; the model saves it.
    let mut a = interactive(&mut r, "chat", "chat", Profile::Standard);
    let said = open(&mut r, &mut a, SAID, Vec::new(), true);
    r.reply(&mut a, vec![], StopReason::ToolUse, None);
    let input = Value::object([
        ("text", Value::from(TEXT)),
        ("kind", Value::from("preference")),
        (
            "evidence",
            Value::object([
                ("seq", Value::from(said)),
                ("span", Value::from("I prefer short answers")),
            ]),
        ),
    ]);
    r.call(&mut a, call("cal_0001", &spec("memory_write"), input, None));
    let saved = vec![Block::text("Saved."), Block::MemoryRef(memory.clone())];
    r.result(&mut a, result("cal_0001", ToolOutcome::Ok, saved), 40);
    r.emit(
        &a,
        Event::Memory(MemoryEvent {
            op: MemoryOp::Created,
            reference: memory.clone(),
            scope: MemoryScope::User,
            evidence_seq: Some(said),
        }),
    );
    close(&mut r, &mut a, "Got it. I'll keep my answers short.");

    // Session B, later: its context carries the memory.
    r.advance(60_000);
    let mut b = interactive(&mut r, "chat", "chat", Profile::Standard);
    open(
        &mut r,
        &mut b,
        "How do I boil an egg?",
        vec![memory.clone()],
        true,
    );
    let answer = text("Put it in boiling water for nine minutes, then into cold water.");
    r.reply(&mut b, answer, StopReason::End, None);
    r.end_step(&mut b, StepOutcome::Complete);
    r.end_turn(&mut b, TurnStop::Done, None);

    // Back in session A: the person asks to forget it.
    r.advance(60_000);
    open(&mut r, &mut a, "Forget that.", vec![memory.clone()], false);
    r.reply(&mut a, vec![], StopReason::ToolUse, None);
    let input = Value::object([("memory_id", Value::from(memory.id.as_str()))]);
    r.call(
        &mut a,
        call("cal_0002", &spec("memory_forget"), input, None),
    );
    let done = result("cal_0002", ToolOutcome::Ok, text("Forgotten."));
    r.result(&mut a, done, 20);
    r.emit(
        &a,
        Event::Memory(MemoryEvent {
            op: MemoryOp::Deleted,
            reference: memory,
            scope: MemoryScope::User,
            evidence_seq: None,
        }),
    );
    close(&mut r, &mut a, "Done: I no longer remember that.");
    r.finish()
}
