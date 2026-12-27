// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! tools-coerce: the files kit, profile standard. The model calls
//! `read_file` with `"lines":"5"`, text where the schema wants a whole
//! number: the call runs with 5, and its result's meta says `coerced:
//! ["lines"]`. The log keeps what the model wrote, so the next request
//! shows `"lines":"5"`. A second call names `ReadFile`, which is repaired
//! to `read_file` with `meta.named`.

use super::build::*;
use super::kits_files::{close, meta, open, spec};
use super::tools_contract::PROMPT;
use crate::recorder::{Ctx, Recorder};
use harness_core::*;

/// The file the session reads, six lines long.
pub const FILE: (&str, &str) = ("Design/a.md", "A\nB\nC\nD\nE\nF\n");

/// A `read_file` call logged under `tool` with the model's `input`, and
/// its result with the files meta and `notes` added.
fn read(r: &mut Recorder, s: &mut Ctx, id: &str, input: Value, out: &str, notes: Value) {
    r.call(s, call(id, &spec("read_file"), input.clone(), None));
    let mut facts = match meta(id, "read_file", &input, false, &[]) {
        Some(Value::Object(m)) => m,
        _ => Default::default(),
    };
    if let Value::Object(n) = notes {
        facts.extend(n);
    }
    let done = ToolResult {
        meta: Some(Value::Object(facts)),
        ..result(id, ToolOutcome::Ok, text(out))
    };
    r.result(s, done, 30);
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, PROMPT);
    open(&mut r, &mut s, "Show me the start of Design/a.md.", true);
    let first = Value::object([("path", Value::from(FILE.0)), ("lines", Value::from("5"))]);
    let coerced = Value::object([("coerced", Value::Array(vec![Value::from("lines")]))]);
    let page = "Design/a.md, lines 1 to 5 of 6. Go on with from_line = 6.\nA\nB\nC\nD\nE\n";
    read(&mut r, &mut s, "cal_0001", first, page, coerced);

    r.end_step(&mut s, StepOutcome::ToolCalls);
    r.step(&mut s, Purpose::Reply, None);
    r.reply(&mut s, text("And the rest."), StopReason::ToolUse, None);
    let rest = Value::object([
        ("path", Value::from(FILE.0)),
        ("from_line", Value::from(6u64)),
    ]);
    let named = Value::object([("named", Value::from("ReadFile"))]);
    let end = "Design/a.md, lines 6 to 6 of 6.\nF\n";
    read(&mut r, &mut s, "cal_0002", rest, end, named);
    close(
        &mut r,
        &mut s,
        "Design/a.md holds the letters A to F, one a line.",
    );
    r.finish()
}
