// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! tools-find: profile intel, kits files and shell, every grant held and
//! changes asked first. The offer shows `list_dir`, `read_file`,
//! `run_command`, `search_files` and `find_tool`; the system text ends
//! with the line naming the rest. Turn 1 searches with `find_tool`, then
//! runs `write_file` through it: the call asks under the found tool's
//! effects, and its result says `meta.forwarded`. Turn 2 forwards one
//! more call. The tool list never changes, so no later step lists it.

use super::build::*;
use super::kits_files::{asked, meta, spec, Ask};
use super::tools_contract::PROMPT;
use crate::recorder::{Ctx, Recorder};
use harness_core::access::PreviewItem;
use harness_core::kits::runtime::{runtime_spec, FIND_TOOL};
use harness_core::kits::FILES_SPECS;
use harness_core::offer::left_out::{left_out_line, LeftOut, LINE_SMALL};
use harness_core::shell::SHELL_SPECS;
use harness_core::*;

/// What `find_tool {query: "write a file"}` answers over [`left_out`].
pub const HITS: &str = "write_file: Create or replace a text file with the whole text, or add text to its end.; fields: path string required, text string required, append boolean\n\
process_write: Send text and a key (enter, none, tab, escape, up, down, ctrl-c, ctrl-d) to the input of a running process.; fields: process string required, key string, text string\n\
edit_file: Replace one place in a text file. find must match one place; if not, give more lines.; fields: path string required, find string required, replace string required, all boolean\n\
trash_path: Move a file or folder to the Trash, where the person can get it back.; fields: path string required\n\
move_path: Move or rename a file or folder inside one linked folder. Never replaces what is there.; fields: from string required, to string required\n\
Run one with use and input.";

fn find_tool() -> ToolSpec {
    runtime_spec(FIND_TOOL)
        .map(|s| s.tool_spec())
        .unwrap_or_else(|| unreachable!())
}

/// The tools the offer shows, in its order.
pub fn offered() -> Vec<ToolSpec> {
    let mut shown: Vec<ToolSpec> = FILES_SPECS
        .iter()
        .filter(|s| s.core)
        .chain(SHELL_SPECS.iter().filter(|s| s.core))
        .map(|s| s.tool_spec())
        .collect();
    shown.sort_by(|a, b| a.name.cmp(&b.name));
    shown.push(find_tool());
    shown
}

/// The tools left out of the offer and found through `find_tool`, in the
/// kits' order.
pub fn left_out() -> Vec<ToolSpec> {
    let kits = FILES_SPECS.iter().chain(SHELL_SPECS.iter());
    kits.filter(|s| !s.core).map(|s| s.tool_spec()).collect()
}

fn system_text() -> String {
    let specs = left_out();
    let names: Vec<LeftOut<'_>> = specs
        .iter()
        .map(|t| LeftOut {
            name: &t.name,
            summary: None,
        })
        .collect();
    let line = left_out_line(&names, LINE_SMALL, false).unwrap_or_default();
    format!("{PROMPT}\n\n{line}")
}

fn open(r: &mut Recorder, s: &mut Ctx, says: &str, tools: Option<Vec<ToolSpec>>) {
    r.turn(s, Cause::User, None);
    r.user(s, says);
    r.context_with(s, None, vec!["Design".to_owned()]);
    r.step(s, Purpose::Reply, tools);
    r.reply(s, text("Let me find the tool."), StopReason::ToolUse, None);
}

fn next_step(r: &mut Recorder, s: &mut Ctx) {
    r.end_step(s, StepOutcome::ToolCalls);
    r.step(s, Purpose::Reply, None);
    r.reply(s, Vec::new(), StopReason::ToolUse, None);
}

fn close(r: &mut Recorder, s: &mut Ctx, answer: &str) {
    r.end_step(s, StepOutcome::ToolCalls);
    r.step(s, Purpose::Reply, None);
    r.reply(s, text(answer), StopReason::End, None);
    r.end_step(s, StepOutcome::Complete);
    r.end_turn(s, TurnStop::Done, None);
    r.advance(20_000);
}

/// `find_tool` forwarding `input` to `tool`: asked, allowed, then done
/// with the found tool's meta and `forwarded`.
fn forward(r: &mut Recorder, s: &mut Ctx, id: &str, tool: &str, pairs: &[(&str, &str)], out: &str) {
    let input = Value::object(pairs.iter().map(|(k, v)| (*k, Value::from(*v))));
    let found = spec(tool);
    let as_text = serde_json::to_string(&input).unwrap_or_default();
    let words = Value::object([("use", Value::from(tool)), ("input", Value::from(as_text))]);
    let logged = ToolCall {
        effects: found.effects.clone(),
        ..call(id, &find_tool(), words, None)
    };
    let label = |k: &str| match k {
        "path" => "Path",
        "text" => "Create or replace with",
        "find" => "Find",
        _ => "Replace with",
    };
    let preview = pairs
        .iter()
        .map(|(k, v)| PreviewItem {
            label: label(k).into(),
            value: (*v).into(),
        })
        .collect();
    let ask = Ask {
        id,
        tool,
        input: input.clone(),
        folder: "f1",
        preview,
        reversible: true,
        logged: Some(logged),
    };
    asked(r, s, ask, Decision::Allow, None);
    let mut facts = match meta(id, tool, &input, true, &[]) {
        Some(Value::Object(m)) => m,
        _ => Default::default(),
    };
    facts.insert("forwarded".into(), Value::from(tool));
    let done = ToolResult {
        meta: Some(Value::Object(facts)),
        ..result(id, ToolOutcome::Ok, text(out))
    };
    r.result(s, done, 30);
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "code", Profile::Intel);
    r.preset_prompt(&mut s, &system_text());

    open(&mut r, &mut s, "Write hi to Design/a.md.", Some(offered()));
    let query = Value::object([("query", Value::from("write a file"))]);
    r.call(&mut s, call("cal_0001", &find_tool(), query, None));
    r.result(&mut s, result("cal_0001", ToolOutcome::Ok, text(HITS)), 2);
    next_step(&mut r, &mut s);
    let write = [("path", "Design/a.md"), ("text", "hi")];
    let created = "Created Design/a.md (2 bytes).";
    forward(&mut r, &mut s, "cal_0002", "write_file", &write, created);
    close(&mut r, &mut s, "I wrote hi to Design/a.md.");

    open(&mut r, &mut s, "Make it hello.", None);
    let edit = [
        ("path", "Design/a.md"),
        ("find", "hi"),
        ("replace", "hello"),
    ];
    let edited = "Edited Design/a.md, matched by the exact text. Lines 1 to 1 now read:\nhello";
    forward(&mut r, &mut s, "cal_0003", "edit_file", &edit, edited);
    close(&mut r, &mut s, "It says hello now.");
    r.finish()
}
