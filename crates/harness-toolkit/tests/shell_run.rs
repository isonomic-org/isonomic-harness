// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `run_command`: the wait, the first line, what is refused before any
//! ask, and the environment a command gets.

mod shell_common;
use harness_core::shell::is_secret_name;
use harness_core::*;
use harness_toolkit::shell::{wait_seconds, ScriptedExec, Step};
use shell_common::*;

fn exits(code: i32, output: &str) -> Step {
    Step::Exit {
        code,
        output: output.into(),
    }
}

// T-SHL-01-1
#[test]
fn wait_seconds_table_zero_to_120() {
    let w = |v: Option<Value>| {
        let input = match v {
            Some(v) => Value::object([("wait_seconds", v)]),
            None => Value::object(Vec::<(String, Value)>::new()),
        };
        wait_seconds(&input)
    };
    for (given, want) in [
        (None, 10),
        (Some(0), 0),
        (Some(1), 1),
        (Some(120), 120),
        (Some(500), 120),
    ] {
        assert_eq!(
            w(given.map(|n: i64| Value::from(n))).ok(),
            Some(want),
            "{given:?}"
        );
    }
    let below = w(Some(Value::from(-1i64))).unwrap_err();
    assert_eq!(below.code, "tool.input");
    let words = w(Some(Value::from("ten"))).unwrap_err();
    assert_eq!(words.code, "tool.input");
    assert_eq!(
        words.message,
        "wait_seconds is a whole number of seconds, 0 to 120."
    );
}

// T-SHL-01-3
#[test]
fn a_non_zero_exit_is_an_ok_result_with_the_code_first() {
    let k = kit();
    k.exec.on("make", exits(3, "a\nb\n"));
    let done = k.run(1, "make");
    assert_eq!(done.outcome, ToolOutcome::Ok);
    assert_eq!(text(&done), "Exit code 3.\nOutput:\na\nb\n");
    assert_eq!(meta(&done, "exit_code"), Some(&Value::from(3i64)));
}

// T-SHL-02-1
#[test]
fn a_command_one_over_the_limit_is_refused_before_any_ask() {
    let k = kit();
    let long = "a".repeat(2_001);
    let refused = k
        .access("run_command", &run_in(&long), &cx("s1", 1))
        .unwrap_err();
    assert_eq!(code(&refused), Some("shell.too_long"));
    assert_eq!(
        text(&refused),
        "The command is 2001 characters and the limit is 2000. Write it to a script file and run that."
    );
    assert!(k.exec.ran().is_empty());
}

// T-SHL-02-2
#[test]
fn a_carriage_return_in_a_command_is_named_with_its_place() {
    let k = kit();
    let input = run_in("echo safe\rrm -rf ~");
    let refused = k.access("run_command", &input, &cx("s1", 1)).unwrap_err();
    assert_eq!(code(&refused), Some("tool.input"));
    assert!(
        text(&refused).starts_with("The command holds U+000D at character 10"),
        "{}",
        text(&refused)
    );
}

// T-SHL-03-1
#[test]
fn command_env_is_the_fixed_list_in_order() {
    let k = kit();
    k.exec.on("env", exits(0, ""));
    k.run(1, "env");
    let env = k.exec.ran().remove(0).env;
    let want = [
        ("NO_COLOR", "1"),
        ("TERM", "dumb"),
        ("PAGER", "cat"),
        ("GIT_PAGER", "cat"),
        ("ISONOMIC_SESSION", "s1"),
    ];
    let got: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(got, want);
}

// T-SHL-03-3
#[test]
fn secret_words_are_matched_in_any_case_and_position() {
    let words = [
        "key",
        "token",
        "secret",
        "password",
        "passwd",
        "credential",
        "auth",
    ];
    let mut seed: u64 = 0x5eed;
    let mut next = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        seed >> 33
    };
    for i in 0..200 {
        let word: String = words[i % words.len()]
            .chars()
            .map(|c| {
                if next() % 2 == 0 {
                    c.to_ascii_uppercase()
                } else {
                    c
                }
            })
            .collect();
        let name = format!(
            "{}{word}{}",
            "X_".repeat((next() % 3) as usize),
            "_V".repeat((next() % 3) as usize)
        );
        assert!(is_secret_name(&name), "{name}");
    }
    assert!(is_secret_name("MONKEY_PATCH") && is_secret_name("AUTHOR"));
    for plain in ["PATH", "HOME", "LANG"] {
        assert!(!is_secret_name(plain), "{plain}");
    }
}

// T-SHL-07-2
#[test]
fn a_fifth_running_command_is_refused_and_names_the_four() {
    let k = kit();
    k.exec.on("make serve", stays());
    for n in 1..=4 {
        k.run(n, "make serve");
    }
    let done = k.run(5, "make serve");
    assert_eq!(code(&done), Some("shell.too_many"));
    assert_eq!(
        text(&done),
        "Four commands are already running: p1, p2, p3, p4. Stop one first."
    );
}

// T-SHL-08-3
#[test]
fn a_trailing_ampersand_gets_the_note() {
    let k = kit();
    k.exec.on("sleep 100 &", exits(0, ""));
    let done = k.run(1, "sleep 100 &");
    assert_eq!(
        text(&done),
        "Exit code 0. No output.\nA command that ends with & is ended with its shell. Use wait_seconds 0 to keep it running."
    );
}

// T-SHL-33-1
#[test]
fn a_permissions_field_on_a_command_is_refused() {
    let k = kit_over(ScriptedExec::host());
    let input = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from("ls")),
        ("sandbox_permissions", Value::from("danger-full-access")),
        ("justification", Value::from("needed")),
    ]);
    let refused = k.access("run_command", &input, &cx("s1", 1)).unwrap_err();
    assert_eq!(code(&refused), Some("tool.input"));
    assert!(
        text(&refused).contains("sandbox_permissions"),
        "{}",
        text(&refused)
    );
    assert!(k.exec.ran().is_empty());
}

fn labels(access: &harness_core::access::Access) -> Vec<&str> {
    access.preview.iter().map(|i| i.label.as_str()).collect()
}

// T-SHL-15-4
#[test]
fn a_background_start_adds_the_keeps_running_item() {
    let k = kit();
    let input = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from("npm run dev")),
        ("wait_seconds", Value::from(0u64)),
    ]);
    let access = k.access("run_command", &input, &cx("s1", 1)).unwrap();
    assert_eq!(labels(&access), ["Command", "Folder", "Keeps running"]);
    assert_eq!(access.remember, Remember::Once);
}

// T-SHL-18-3
#[test]
fn the_card_of_an_input_command_says_takes_input() {
    let k = kit();
    k.exec.on("python3", Step::Reads { exit: 0 });
    let input = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from("python3")),
        ("input", Value::from(true)),
    ]);
    let access = k.access("run_command", &input, &cx("s1", 1)).unwrap();
    assert_eq!(labels(&access), ["Command", "Folder", "Takes input"]);
    // The kept plan is seen in the command it runs.
    k.call("run_command", &input, &cx("s1", 1));
    let ran = k.exec.ran().pop().unwrap();
    assert_eq!(ran.input, harness_toolkit::shell::Stdin::Terminal);
    assert!(ran.env.contains(&("TERM".to_owned(), "xterm".to_owned())));
}
