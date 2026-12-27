// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The texts of reads and stops: an empty read, a second one, an ended
//! process stopped, a command seen waiting, and a process the person
//! stopped.

mod shell_common;
use harness_core::process::{ProcessStopped, StoppedBy};
use harness_core::*;
use harness_toolkit::shell::{ShellKit, Step};
use shell_common::*;

fn read(k: &Kit, n: u32) -> String {
    let done = k.go("process_read", &args([("process", "p1")]), &cx("s1", n));
    text(&done).to_owned()
}

// T-SHL-09-3
#[test]
fn a_second_empty_read_tells_the_model_to_wait() {
    let k = kit();
    k.exec.on(
        "make serve",
        Step::Stay {
            first: "listening\n".into(),
            later: Vec::new(),
            exit: None,
        },
    );
    k.run(1, "make serve");
    assert_eq!(read(&k, 2), "Process p1 is still running. No new output.");
    assert_eq!(
        read(&k, 3),
        "Process p1 is still running. No new output.\nNothing new. Use wait_seconds to wait for output."
    );
}

// T-SHL-10-3
#[test]
fn stopping_an_ended_unread_process_gives_its_code() {
    let k = kit();
    k.exec.on(
        "make fail",
        Step::Ended {
            code: 2,
            output: "boom\n".into(),
        },
    );
    let input = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from("make fail")),
        ("wait_seconds", Value::from(0u64)),
    ]);
    k.go("run_command", &input, &cx("s1", 1));
    let done = k.go("process_stop", &args([("process", "p1")]), &cx("s1", 2));
    assert_eq!(
        text(&done),
        "Process p1 had already ended with exit code 2.\nLast output:\nboom\n"
    );
}

// T-SHL-21-1
#[test]
fn a_command_seen_waiting_returns_early_as_a_process() {
    let k = kit();
    k.exec.on(
        "sh ask.sh",
        Step::Prompt {
            first: "Name: ".into(),
            replies: Vec::new(),
            exit: None,
        },
    );
    let input = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from("sh ask.sh")),
        ("wait_seconds", Value::from(10u64)),
        ("input", Value::from(true)),
    ]);
    let done = k.go("run_command", &input, &cx("s1", 1));
    assert_eq!(
        text(&done),
        "Waiting for input after 0 s, as process p1. Answer with process_write.\nOutput so far:\nName: "
    );
    assert_eq!(meta(&done, "waiting"), Some(&Value::from(true)));
}

// T-SHL-23-2
#[test]
fn a_read_after_a_persons_stop_says_who_stopped_it() {
    let k = kit();
    let shell = ShellKit::new(k.exec.clone(), k.grants.clone());
    let stopped = Event::ProcessStopped(ProcessStopped {
        process: "p1".into(),
        by: StoppedBy::Person,
    });
    let log = vec![SessionEvent {
        session: SessionId::from("s1"),
        seq: 1,
        at: 0,
        turn: None,
        step: None,
        event: stopped,
    }];
    shell.loaded(&SessionId::from("s1"), &log);
    let k = Kit {
        tools: shell.shell_tools(),
        ..k
    };
    let input = args([("process", "p1")]);
    let refused = k.access("process_read", &input, &cx("s1", 1)).unwrap_err();
    assert_eq!(code(&refused), Some("shell.unknown_process"));
    assert_eq!(text(&refused), "The person stopped p1.");
}
