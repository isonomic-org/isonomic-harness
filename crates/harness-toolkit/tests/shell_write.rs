// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `process_write`: every check that comes before the card, in order, and
//! the password prompt the model may not answer.

mod shell_common;
use harness_core::*;
use harness_toolkit::shell::Step;
use harness_tools::ToolDone;
use shell_common::*;

/// p1 runs without input, p2 has ended with 0, p3 waits on `prompt`.
fn three(prompt: &str) -> Kit {
    let k = kit();
    k.exec.on("make serve", stays());
    k.exec.on(
        "make once",
        Step::Ended {
            code: 0,
            output: "done\n".into(),
        },
    );
    k.exec.on(
        "npm init",
        Step::Prompt {
            first: prompt.into(),
            replies: vec![("y".into(), "ok\n".into())],
            exit: Some(0),
        },
    );
    k.run(1, "make serve");
    let background = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from("make once")),
        ("wait_seconds", Value::from(0u64)),
    ]);
    k.go("run_command", &background, &cx("s1", 2));
    let asked = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from("npm init")),
        ("input", Value::from(true)),
    ]);
    let done = k.go("run_command", &asked, &cx("s1", 3));
    assert_eq!(
        meta(&done, "process"),
        Some(&Value::from("p3")),
        "{}",
        text(&done)
    );
    k
}

fn write(k: &Kit, input: Value) -> ToolDone {
    k.access("process_write", &input, &cx("s1", 9)).unwrap_err()
}

// T-SHL-19-2
#[test]
fn checks_before_approval_run_in_order() {
    let k = three("Continue? [y/N] ");
    let cases = [
        (
            args([("process", "p9"), ("text", "y")]),
            "shell.unknown_process",
            None,
        ),
        (
            args([("process", "p2"), ("text", "y")]),
            "shell.ended",
            None,
        ),
        (
            args([("process", "p1"), ("text", "y")]),
            "shell.no_input",
            Some("p1 was started without input. Start it again with input true."),
        ),
        (
            args([("process", "p3")]),
            "tool.input",
            Some("Give text or a key. To only read, use process_read."),
        ),
        (
            args([("process", "p3"), ("text", &"a".repeat(2_001))]),
            "shell.too_long",
            None,
        ),
    ];
    for (input, want, said) in cases {
        let done = write(&k, input);
        assert_eq!(code(&done), Some(want), "{}", text(&done));
        if let Some(said) = said {
            assert_eq!(text(&done), said);
        }
    }
    let ended = write(&k, args([("process", "p2"), ("text", "y")]));
    assert!(text(&ended).starts_with("p2 "), "{}", text(&ended));
    assert!(k.exec.writes().is_empty());
}

// T-SHL-02-3
#[test]
fn process_text_with_an_escape_sequence_is_refused() {
    let k = three("Continue? [y/N] ");
    let done = write(&k, args([("process", "p3"), ("text", "y\u{1b}[2K")]));
    assert_eq!(code(&done), Some("tool.input"));
    assert!(
        text(&done).contains("U+001B at character 2"),
        "{}",
        text(&done)
    );
    assert!(k.exec.writes().is_empty());
}

// T-SHL-22-4
#[test]
fn the_model_cannot_answer_a_secret_prompt() {
    let k = three("[sudo] password for kim:");
    let done = write(&k, args([("process", "p3"), ("text", "letmein")]));
    assert_eq!(code(&done), Some("shell.secret_prompt"));
    assert_eq!(
        text(&done),
        "p3 is asking for a password. The person can type it; wait with process_read."
    );
    assert!(k.exec.writes().is_empty());
}

#[test]
fn a_write_asks_with_its_card_and_gives_what_followed() {
    let k = three("Continue? [y/N] ");
    let input = args([("process", "p3"), ("text", "y")]);
    let access = k.access("process_write", &input, &cx("s1", 9)).unwrap();
    let labels: Vec<&str> = access.preview.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Process",
            "Running for",
            "Waiting on",
            "Text",
            "Key",
            "Note"
        ]
    );
    let done = k.call("process_write", &input, &cx("s1", 9));
    assert_eq!(
        text(&done),
        "Sent to process p3.\nProcess p3 ended with exit code 0.\nNew output:\ny\nok\n"
    );
    assert_eq!(meta(&done, "ended"), Some(&Value::from(true)));
}
