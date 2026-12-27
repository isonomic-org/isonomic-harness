// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Engine notices: a process that ended between steps becomes one line
//! of the next request, written at a safe place; the shell line is part of
//! the system text when the session is told which shell runs commands.

mod common;
use common::*;
use harness_core::process::{EndReason, ProcessEnded};
use harness_core::shell::shell_line;
use harness_core::*;
use harness_loop::*;

fn ended(process: &str, code: i32) -> Event {
    Event::ProcessEnded(ProcessEnded {
        process: process.into(),
        code: Some(code),
        reason: EndReason::Exit,
    })
}

// T-SHL-14-1
#[test]
fn an_ended_process_becomes_one_line_before_the_next_request() {
    let mut d = Driver::new(vec![]);
    d.user("Start the server.");
    d.reply("Started.");
    d.reply("Server start");
    d.send(Input::Notice(ended("p1", 0)));
    assert_eq!(d.types().last().map(String::as_str), Some("process.ended"));
    d.user("Is it still up?");
    let req = d.last_request();
    let all = texts(&req.messages);
    let line = "[Process p1 ended with exit code 0. Read its output with process_read.]";
    assert_eq!(
        all.iter().filter(|t| t.contains(line)).count(),
        1,
        "{all:?}"
    );
    let last_user = req
        .messages
        .iter()
        .rev()
        .find(|m| m.role == harness_log::model::Role::User)
        .expect("a user message");
    let text = texts(std::slice::from_ref(last_user)).join("\n");
    assert!(!text.contains("p1 wrote"), "nothing the process wrote");
    assert!(all.iter().any(|t| t.ends_with(line)), "{all:?}");
    d.check();
}

#[test]
fn a_notice_during_a_step_waits_for_its_end() {
    let now = spec("now", ToolKind::Engine, &[], Concurrency::Parallel);
    let mut d = Driver::new(vec![now]);
    d.user("What time is it?");
    d.call_tools(&[("now", "{}")]);
    d.send(Input::Notice(ended("p2", 1)));
    assert!(!d.types().iter().any(|t| t == "process.ended"), "held");
    let call = d.runs.last().unwrap().0.call.clone();
    d.tool_ok(&call, "12:00");
    let types = d.types();
    let at = types
        .iter()
        .position(|t| t == "process.ended")
        .expect("written");
    assert_eq!(types[at - 1], "step.end", "{types:?}");
    assert_eq!(types[at + 1], "step.start", "{types:?}");
    let line = "[Process p2 ended with exit code 1. Read its output with process_read.]";
    assert!(texts(&d.last_request().messages)
        .iter()
        .any(|t| t.contains(line)));
    d.reply("Noon.");
    d.check();
}

#[test]
fn a_notice_held_when_the_session_fails_is_written_before_the_failure() {
    let now = spec("now", ToolKind::Engine, &[], Concurrency::Parallel);
    for in_tools in [true, false] {
        let mut d = Driver::new(vec![now.clone()]);
        d.user("What time is it?");
        if in_tools {
            d.call_tools(&[("now", "{}")]);
        }
        d.send(Input::Notice(ended("p3", 0)));
        assert!(!d.types().iter().any(|t| t == "process.ended"), "held");
        d.send(Input::Fail(ErrorInfo::new("loop.hang", "It hung.")));
        let types = d.types();
        let at = types.iter().position(|t| t == "process.ended");
        let failed = types.iter().rposition(|t| t == "session.status");
        assert!(at.is_some() && at < failed, "{types:?}");
        assert_eq!(types.iter().filter(|t| *t == "process.ended").count(), 1);
    }
}

// T-SHL-25-1
#[test]
fn the_shell_line_is_built_from_the_backend() {
    let line = shell_line("zsh", "macOS");
    assert_eq!(
        line,
        "Commands run with zsh on macOS, each in a fresh shell. Use the path field, not cd. Quote names with spaces."
    );
    let run = spec("run_command", ToolKind::Engine, &[], Concurrency::Serial);
    let mut cfg = Config::new(preset("chat"), None, vec![run]);
    cfg.shell = Some(line.clone());
    let mut d = Driver::with(cfg);
    d.user("List the folder.");
    let system = &d.last_request().system;
    assert_eq!(system.matches(line.as_str()).count(), 1, "{system}");
    assert_eq!(shell_line("sh", ""), "Commands run with sh, each in a fresh shell. Use the path field, not cd. Quote names with spaces.");
    d.reply("Done.");
    d.check();
}
