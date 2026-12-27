// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! After a restart the processes of a session are gone: the next shell
//! result says which, once, and a read of one says why.

mod shell_bench;
use harness_core::*;
use harness_toolkit::shell::{ScriptedExec, Step};
use shell_bench::*;
use std::sync::Arc;

fn last_result(b: &Bench, s: &SessionId) -> ToolResult {
    let log = b.m.log(s).into_iter().rev();
    let mut results = log.filter_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    results.next().expect("a result")
}

// T-SHL-13-3
#[test]
fn after_a_restart_the_next_shell_result_says_which_are_gone() {
    let first = bench();
    let s = first.create(&first.a);
    first.run(&s, "make serve", "");
    first.run(&s, "make serve", "");
    let exec = Arc::new(ScriptedExec::host());
    exec.on(
        "ls",
        Step::Exit {
            code: 0,
            output: "notes.md\n".into(),
        },
    );
    let b = restarted(&first, exec);
    b.m.block_on(b.m.host.open_session(&b.a, &s)).unwrap();
    let gone = "Processes from before the restart are gone: p1, p2.";
    b.run(&s, "ls", "");
    let said = b.results(&s).pop().unwrap();
    assert!(said.ends_with(gone), "{said}");
    b.calls(&s, "process_read", "{\"process\":\"p1\"}");
    let read = last_result(&b, &s);
    let error = read.error.expect("an error");
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("shell.unknown_process", "p1 ended when the app restarted.")
    );
    b.run(&s, "ls", "");
    let third = b.results(&s).pop().unwrap();
    assert!(!third.contains("before the restart"), "{third}");
}
