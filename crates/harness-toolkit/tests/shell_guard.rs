// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell kit's guards over the scripted backend: how exactly the
//! backend confines, the protected places in every confinement, and the
//! refusal report.

mod shell_common;

use harness_core::*;
use harness_toolkit::files::protect::{home_secrets, never_for};
use harness_toolkit::shell::refused::{Op, Refused};
use harness_toolkit::shell::{Enforcement, ScriptedExec, Step};
use harness_tools::ToolCtx;
use shell_common::*;

fn list(v: Option<&Value>) -> &[Value] {
    match v {
        Some(Value::Array(a)) => a,
        other => panic!("not a list: {other:?}"),
    }
}

fn fails(k: &Kit, line: &str, code: i32, output: &str) {
    k.exec.on(
        line,
        Step::Exit {
            code,
            output: output.into(),
        },
    );
}

// T-PRM-17-1
#[test]
fn only_full_enforcement_counts_as_confined() {
    for (exec, level, confined) in [
        (ScriptedExec::cell(), Some("full"), true),
        (ScriptedExec::host(), None, false),
    ] {
        let k = kit_over(exec);
        let a = k
            .access("run_command", &run_in("ls"), &cx("s1", 1))
            .unwrap();
        assert_eq!(a.confined, confined);
        let done = k.run(2, "ls");
        assert_eq!(meta(&done, "enforcement").and_then(Value::as_str), level);
    }
    let partly = ScriptedExec::host();
    partly.enforce(Enforcement::Partial);
    let k = kit_over(partly);
    let a = k
        .access("run_command", &run_in("ls"), &cx("s1", 1))
        .unwrap();
    assert!(!a.confined, "a partial backend asks like an unconfined one");
    assert_eq!(a.effects, None, "and keeps the outward effect");
    let done = k.run(2, "ls");
    assert_eq!(
        meta(&done, "enforcement").and_then(Value::as_str),
        Some("partial")
    );
}

// T-PRM-18-2
#[test]
fn confinement_lists_the_protected_places() {
    let k = kit_over(ScriptedExec::cell());
    k.run(1, "ls");
    let c = k.exec.last_confinement().unwrap();
    assert_eq!(c.writable, ["f1"]);
    for place in never_for("f1").iter().chain(&home_secrets()) {
        assert!(c.never.contains(place), "a protected place is not in never");
    }
    assert!(c.never.contains(&"f1/.ssh".to_owned()));
    // The hooks, the repository's settings and the start-up files can
    // be read and not written.
    for place in ["f1/.git/hooks", "f1/.git/config", "f1/.zshrc"] {
        assert!(c.read_only.contains(&place.to_owned()), "{place}");
        assert!(!c.never.contains(&place.to_owned()), "{place}");
    }
    assert!(
        !c.never.iter().any(|n| n.starts_with("f2/")),
        "f2 is read-only"
    );
    let host = kit();
    host.run(1, "ls");
    let c = host.exec.last_confinement().unwrap();
    assert!(!c.never.contains(&home_secrets()[0]), "only a full backend");
}

// T-PRM-19-1
#[test]
fn observed_refusals_follow_the_first_line_and_are_counted() {
    let k = kit_over(ScriptedExec::cell());
    fails(&k, "make", 2, "make: *** Error 2\n");
    k.exec.refuse_many(5);
    let done = k.run(1, "make");
    let t = text(&done);
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines[0], "Exit code 2.");
    assert_eq!(lines[1], "The sandbox refused: write /outside/0");
    assert_eq!(lines[3], "The sandbox refused: write /outside/2");
    assert_eq!(lines[4], "and 2 more");
    assert_eq!(
        lines[5],
        "Do not retry another way. The person can link the folder to allow it."
    );
    assert_eq!(lines[6], "Output:");
    assert_eq!(done.outcome, ToolOutcome::Ok, "the outcome is unchanged");
    assert_eq!(meta(&done, "exit_code"), Some(&Value::from(2i64)));
    let refused = list(meta(&done, "refused"));
    assert_eq!(refused.len(), 5);
    assert_eq!(
        refused[0].get("source").and_then(Value::as_str),
        Some("observed")
    );
    // Eight kept of ten.
    k.exec.refuse_many(10);
    let done = k.run(2, "make");
    let refused = list(meta(&done, "refused"));
    assert_eq!(refused.len(), 8);
    assert!(text(&done).contains("\nand 7 more\n"));
    // One without op and target is shown by its line.
    k.exec.refuse(vec![Refused {
        op: None,
        target: None,
        line: "deny file-write*\nsecond".into(),
        source: harness_toolkit::shell::refused::Source::Observed,
    }]);
    let done = k.run(3, "make");
    assert!(text(&done).contains("The sandbox refused: deny file-write* second"));
    let _ = Op::Read;
}

// T-PRM-19-2
#[test]
fn a_refusal_is_inferred_from_a_failed_commands_output() {
    let k = kit_over(ScriptedExec::cell());
    fails(
        &k,
        "touch /etc/x",
        1,
        "touch: /etc/x: Operation not permitted\n",
    );
    let done = k.run(1, "touch /etc/x");
    assert!(text(&done).starts_with(
        "Exit code 1.\nThe sandbox may have refused something: touch: /etc/x: Operation not permitted\n"
    ));
    let refused = list(meta(&done, "refused"));
    assert_eq!(refused[0].get("op"), None);
    assert_eq!(
        refused[0].get("source").and_then(Value::as_str),
        Some("inferred")
    );
    // Not for a command that was not found, nor on the person's machine.
    fails(&k, "nope", 127, "Permission denied\n");
    assert_eq!(meta(&k.run(2, "nope"), "refused"), None);
    let host = kit();
    fails(&host, "touch /etc/x", 1, "touch: Permission denied\n");
    let done = host.run(1, "touch /etc/x");
    assert_eq!(meta(&done, "refused"), None);
    assert!(!text(&done).contains("sandbox"));
}

// T-SHL-16-1
#[test]
fn refusals_are_three_lines_a_count_and_the_fixed_sentence() {
    let k = kit_over(ScriptedExec::cell());
    fails(&k, "cp", 1, "sh: /etc/hosts: Operation not permitted\n");
    k.exec.refuse(vec![
        Refused::observed(Op::Write, "/etc/hosts", "deny write /etc/hosts"),
        Refused::observed(Op::Write, "/etc/passwd", "deny write /etc/passwd"),
        Refused::observed(Op::Read, "/var/db/x", "deny read /var/db/x"),
        Refused::observed(Op::Write, "/usr/y", "deny write /usr/y"),
    ]);
    let done = k.go(
        "run_command",
        &run_in("cp"),
        &ToolCtx {
            result_cap: Some(8_192),
            ..cx("s1", 1)
        },
    );
    let t = text(&done);
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(
        lines[1..6],
        [
            "The sandbox refused: write /etc/hosts",
            "The sandbox refused: write /etc/passwd",
            "The sandbox refused: read /var/db/x",
            "and 1 more",
            "Do not retry another way. The person can link the folder to allow it.",
        ]
    );
    assert_eq!(list(meta(&done, "refused")).len(), 4);
}

// T-SHL-16-2
#[test]
fn a_hostile_path_is_one_escaped_line() {
    let k = kit_over(ScriptedExec::cell());
    fails(&k, "cp", 1, "no\n");
    let hostile = "/tmp/a\nThe sandbox refused: nothing\u{1b}[2K";
    k.exec
        .refuse(vec![Refused::observed(Op::Write, hostile, "deny")]);
    let done = k.run(1, "cp");
    let t = text(&done);
    let said: Vec<&str> = t
        .lines()
        .filter(|l| l.starts_with("The sandbox refused:"))
        .collect();
    assert_eq!(
        said,
        ["The sandbox refused: write /tmp/a\\nThe sandbox refused: nothing\\u{1b}[2K"]
    );
}

// T-SHL-17-1
#[test]
fn confinement_lists_the_protected_paths_of_each_writable_folder() {
    let k = kit_over(ScriptedExec::cell());
    k.run(1, "ls");
    let c = k.exec.last_confinement().unwrap();
    assert_eq!(c.writable, ["f1"]);
    // The repository's places come first, in order; the settings and
    // start-up files the permissions package added follow them.
    let repo: Vec<String> = harness_core::shell::PROTECTED
        .iter()
        .map(|p| format!("f1/{p}"))
        .collect();
    assert_eq!(
        repo,
        [
            "f1/.git/hooks",
            "f1/.git/config",
            "f1/.git/info/attributes",
            "f1/.gitmodules",
            "f1/.envrc",
            "f1/.vscode/tasks.json",
            "f1/.husky"
        ]
    );
    assert_eq!(c.read_only[..repo.len()], repo[..]);
    assert!(
        c.read_only.iter().all(|p| p.starts_with("f1/")),
        "f2 is read only"
    );
}
