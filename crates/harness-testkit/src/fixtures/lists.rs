// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! lists: on the built-in `test` preset, the to-do list and the plan as
//! the loop writes them. Two items are added, the first started and
//! checked off; then a plan of two steps is recorded and a plan with no
//! steps is refused, so the recorded plan stays.

use super::build::*;
use super::script::*;
use crate::tools;
use harness_core::*;

// The texts of the two items.
const ITEMS: [&str; 2] = ["Read the brief", "Draft the outline"];

/// One step whose call is `tool` with `input`, answered with `said`.
fn list_call(x: &mut Script, id: &str, tool: &ToolSpec, input: Value, said: &str, ok: bool) {
    let offered = (x.steps == 0).then(|| vec![tools::plan_record(), tools::todo_list()]);
    let began = x.step(offered, true);
    x.reply(
        began,
        "",
        StopReason::ToolUse,
        usage(60 + 10 * x.steps as u64, 8),
    );
    x.r.call(&mut x.s, call(id, tool, input, None));
    let outcome = if ok {
        ToolOutcome::Ok
    } else {
        ToolOutcome::Error
    };
    let mut done = result(id, outcome, text(said));
    if !ok {
        done.error = Some(ErrorInfo::new("tool.input", said));
    }
    x.r.result(&mut x.s, done, 1);
    let used = usage(60 + 10 * x.steps as u64, 8);
    x.end_step(began, StepOutcome::ToolCalls, Some(used));
}

fn todo(action: &str, item: &str) -> Value {
    Value::object([("action", Value::from(action)), ("item", Value::from(item))])
}

fn plan(steps: &[&str]) -> Value {
    let list = Value::Array(steps.iter().map(|s| Value::from(*s)).collect());
    Value::object([("steps", list)])
}

pub fn record() -> Vec<SessionEvent> {
    let mut x = Script::on_test(Profile::Standard);
    x.ask("Help me write the report: read the brief, then draft the outline.");
    let (t, p) = (tools::todo_list(), tools::plan_record());
    list_call(
        &mut x,
        "cal_0001",
        &t,
        todo("add", ITEMS[0]),
        "Added.",
        true,
    );
    list_call(
        &mut x,
        "cal_0002",
        &t,
        todo("add", ITEMS[1]),
        "Added.",
        true,
    );
    list_call(&mut x, "cal_0003", &t, todo("start", "1"), "Started.", true);
    list_call(
        &mut x,
        "cal_0004",
        &t,
        todo("done", "1"),
        "Checked off.",
        true,
    );
    let said = "Plan recorded: 2 steps.";
    list_call(&mut x, "cal_0005", &p, plan(&["A", "B"]), said, true);
    list_call(
        &mut x,
        "cal_0006",
        &p,
        plan(&[]),
        "plan needs `steps`.",
        false,
    );
    let began = x.step(None, true);
    x.answer(
        began,
        "The brief is read; the outline is next.",
        usage(130, 10),
    );
    x.end_turn();
    x.r.emit_title(&mut x.s, "Help me write the report", TitleSource::Heuristic);
    x.r.finish()
}
