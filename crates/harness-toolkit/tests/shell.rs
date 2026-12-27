// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The three shell tools over the scripted backend: what a call resolves
//! to, what is refused before any approval, and the results' text and
//! meta. Stops are in `shell_stop.rs`.

mod shell_common;

use harness_core::access::{Access, Scope};
use harness_core::shell::{COMMAND_MAX, PROCESS_MAX, SHELL_SPECS};
use harness_core::*;
use harness_toolkit::shell::{ExecError, ScriptedExec, Step};
use harness_tools::ToolCtx;
use shell_common::*;

#[test]
fn a_command_resolves_to_its_folder_with_the_whole_command_once_only() {
    let k = kit();
    let long = format!("echo {}", "a".repeat(1500));
    let a = k
        .access("run_command", &run_in(&long), &cx("s1", 1))
        .unwrap();
    assert_eq!(a.scope, folder("f1", "Design"));
    assert_eq!(a.preview[0].label, "Command");
    assert_eq!(a.preview[0].value, long, "the preview is never cut short");
    assert_eq!(
        (a.preview[1].label.as_str(), a.preview[1].value.as_str()),
        ("Folder", "Design")
    );
    assert_eq!(a.preview.len(), 2);
    assert_eq!(a.remember, Remember::Once);
    assert!(!a.reversible);
    assert!(!a.confined);
    assert_eq!(a.effects, None);
    // A folder inside the linked one.
    let inside = args([("path", "Design/site/src"), ("command", "ls")]);
    let a = k.access("run_command", &inside, &cx("s1", 2)).unwrap();
    assert_eq!(a.preview[1].value, "Design/site/src");
    assert_eq!(
        k.call("run_command", &inside, &cx("s1", 2)).outcome,
        ToolOutcome::Ok
    );
    let ran = k.exec.ran();
    assert_eq!(
        (ran[0].folder.as_str(), ran[0].dir.as_str()),
        ("f1", "site/src")
    );
}

#[test]
fn a_known_pattern_is_marked_on_the_preview_and_changes_nothing_else() {
    let k = kit();
    let plain = k
        .access("run_command", &run_in("ls"), &cx("s1", 1))
        .unwrap();
    let marked = k
        .access("run_command", &run_in("sudo rm -rf build"), &cx("s1", 2))
        .unwrap();
    let warning = &marked.preview[2];
    assert_eq!(warning.label, "Warning");
    assert_eq!(
        warning.value,
        "Deletes files and folders for good, not to the Trash.\nRuns with administrator rights."
    );
    // The mark neither approves nor blocks: the rest of the access is the same.
    assert_eq!(
        (
            marked.remember,
            marked.reversible,
            marked.confined,
            marked.effects
        ),
        (
            plain.remember,
            plain.reversible,
            plain.confined,
            plain.effects
        )
    );
}

#[test]
fn a_command_over_the_limit_is_refused_before_any_approval() {
    let k = kit();
    let at = "é".repeat(COMMAND_MAX);
    assert!(k.access("run_command", &run_in(&at), &cx("s1", 1)).is_ok());
    let over = "é".repeat(COMMAND_MAX + 1);
    let refused = k
        .access("run_command", &run_in(&over), &cx("s1", 2))
        .unwrap_err();
    assert_eq!(code(&refused), Some("shell.too_long"));
    assert_eq!(
        text(&refused),
        "The command is 2001 characters and the limit is 2000. Write it to a script file and run that."
    );
    // Nothing was kept for it, so it cannot run either.
    let done = k.call("run_command", &run_in(&over), &cx("s1", 2));
    assert_eq!(code(&done), Some("tool.unresolved"));
    assert!(k.exec.ran().is_empty());
}

#[test]
fn a_command_with_hidden_or_display_changing_characters_is_refused_before_any_approval() {
    let k = kit();
    let rows = [
        "echo safe \u{1b}[2K\u{1b}[1Grm -rf ~",
        "echo safe\rrm -rf ~",
        "echo ok\u{8}\u{8}rm -rf ~",
        "ls \u{202E}txt.hs",
        "rm -rf\u{200B} build",
    ];
    for (n, command) in rows.into_iter().enumerate() {
        let n = n as u32 + 1;
        let refused = k
            .access("run_command", &run_in(command), &cx("s1", n))
            .unwrap_err();
        assert_eq!(code(&refused), Some("tool.input"), "{command:?}");
        assert!(
            text(&refused).contains("could not see what runs"),
            "{command:?}"
        );
        // Nothing was kept for it, so it cannot run either.
        let done = k.call("run_command", &run_in(command), &cx("s1", n));
        assert_eq!(code(&done), Some("tool.unresolved"));
    }
    assert!(k.exec.ran().is_empty());
    let refused = k
        .access("run_command", &run_in("echo a\u{1b}b"), &cx("s1", 9))
        .unwrap_err();
    assert!(text(&refused).starts_with("The command holds U+001B at character 7,"));
    let path = args([("path", "Design/\u{202E}fdp"), ("command", "ls")]);
    let refused = k.access("run_command", &path, &cx("s1", 11)).unwrap_err();
    assert!(text(&refused).starts_with("The path holds U+202E at character 8,"));
    // Escapes written as text, newlines and tabs are ordinary.
    let plain = "printf '\\033[2K'\nmake\tall";
    assert!(k
        .access("run_command", &run_in(plain), &cx("s1", 10))
        .is_ok());
}

#[test]
fn every_field_missing_or_malformed_is_a_readable_error() {
    let k = kit();
    let c = cx("s1", 1);
    let bad = |name: &str, input: Value| {
        code(&k.access(name, &input, &c).unwrap_err()).map(str::to_owned)
    };
    let input = Some("tool.input".to_owned());
    let not_linked = Some("files.not_linked".to_owned());
    // command
    assert_eq!(bad("run_command", args([("path", "Design")])), input);
    assert_eq!(bad("run_command", run_in("   ")), input);
    let number = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from(7u64)),
    ]);
    assert_eq!(bad("run_command", number), input);
    // path
    assert_eq!(bad("run_command", args([("command", "ls")])), not_linked);
    assert_eq!(
        bad("run_command", args([("path", ""), ("command", "ls")])),
        not_linked
    );
    assert_eq!(
        bad("run_command", args([("path", "/etc"), ("command", "ls")])),
        not_linked
    );
    assert_eq!(
        bad("run_command", args([("path", "~"), ("command", "ls")])),
        not_linked
    );
    assert_eq!(
        bad("run_command", args([("path", "Photos"), ("command", "ls")])),
        not_linked
    );
    assert_eq!(
        bad(
            "run_command",
            args([("path", "Design/../.."), ("command", "ls")])
        ),
        Some("files.outside_folder".to_owned())
    );
    // wait_seconds
    let waits = |w: Value| {
        Value::object([
            ("path", Value::from("Design")),
            ("command", Value::from("ls")),
            ("wait_seconds", w),
        ])
    };
    assert_eq!(bad("run_command", waits(Value::from("soon"))), input);
    assert_eq!(bad("run_command", waits(Value::from(1.5))), input);
    assert_eq!(bad("run_command", waits(Value::Bool(true))), input);
    // process
    for name in ["process_read", "process_stop"] {
        assert_eq!(bad(name, args([])), input);
        assert_eq!(bad(name, args([("process", " ")])), input);
        assert_eq!(
            bad(name, Value::object([("process", Value::from(1u64))])),
            input
        );
        assert_eq!(
            bad(name, args([("process", "p9")])),
            Some("shell.unknown_process".to_owned())
        );
    }
    assert!(k.exec.ran().is_empty());
}

#[test]
fn the_wait_is_ten_seconds_by_default_and_kept_inside_its_limits() {
    let k = kit();
    let waits = [
        (None, 10_000),
        (Some(Value::from(1u64)), 1_000),
        (Some(Value::from(45u64)), 45_000),
        (Some(Value::from(120u64)), 120_000),
        (Some(Value::from(121u64)), 120_000),
        (Some(Value::from(86_400u64)), 120_000),
        (Some(Value::from(0u64)), 0),
    ];
    for (n, (wait, want)) in waits.into_iter().enumerate() {
        let mut fields = vec![
            ("path", Value::from("Design")),
            ("command", Value::from("ls")),
        ];
        fields.extend(wait.map(|w| ("wait_seconds", w)));
        let done = k.go("run_command", &Value::object(fields), &cx("s1", n as u32));
        assert_eq!(done.outcome, ToolOutcome::Ok);
        assert_eq!(k.exec.ran().last().unwrap().wait_ms, want, "row {n}");
    }
}

#[test]
fn the_confinement_comes_from_the_grants() {
    let k = kit();
    k.run(1, "ls");
    let c = k.exec.last_confinement().unwrap();
    // Design may be written; Archive, linked for reading, may not.
    assert_eq!(c.writable, ["f1"]);
    // The engine's own places first, then the writable folder's
    // protected ones (`shell_guard.rs` has the whole list); its hooks
    // are read-only.
    assert_eq!(c.never[0], "engine");
    assert!(c.read_only.contains(&"f1/.git/hooks".to_owned()));
    assert!(!c.network, "the network is off without the web grant");
    k.grants.issue(grant(
        Effect::IngestsUntrustedContent,
        Scope {
            kind: ScopeKind::Web,
            id: "pages".into(),
            label: "the web".into(),
        },
    ));
    k.run(2, "ls");
    assert!(k.exec.last_confinement().unwrap().network);
    // A revoked write grant is gone from the next command's confinement.
    k.grants
        .revoke(&AppId::from("chat"), &folder("f1", "Design"));
    k.grants
        .issue(grant(Effect::ReadsPrivateData, folder("f1", "Design")));
    k.run(3, "ls");
    assert!(k.exec.last_confinement().unwrap().writable.is_empty());
}

#[test]
fn a_confined_backend_without_the_network_drops_the_outward_effect() {
    let k = kit_over(ScriptedExec::cell());
    let a = k
        .access("run_command", &run_in("ls"), &cx("s1", 1))
        .unwrap();
    assert!(a.confined);
    let narrowed = a
        .effects
        .clone()
        .expect("a confined access says what it can do");
    assert!(!narrowed.contains(&Effect::ActsOutward));
    assert_eq!(narrowed.len(), 4);
    let declared = SHELL_SPECS[0].tool_spec().effects;
    assert_eq!(Access::narrow(Some(&a), &declared), narrowed);
    // With the web grant the command can reach out, so nothing is dropped.
    k.grants.issue(grant(
        Effect::IngestsUntrustedContent,
        Scope {
            kind: ScopeKind::Web,
            id: "pages".into(),
            label: "the web".into(),
        },
    ));
    let a = k
        .access("run_command", &run_in("ls"), &cx("s1", 2))
        .unwrap();
    assert_eq!(a.effects, None);
    // The person's machine never narrows.
    let host = kit();
    let a = host
        .access("run_command", &run_in("ls"), &cx("s1", 1))
        .unwrap();
    assert_eq!((a.confined, a.effects), (false, None));
}

#[test]
fn a_command_that_ends_gives_its_exit_code_and_output() {
    let k = kit();
    k.exec.on(
        "make test",
        Step::Exit {
            code: 101,
            output: "test a ... FAILED\n".into(),
        },
    );
    k.exec.on(
        "true",
        Step::Exit {
            code: 0,
            output: String::new(),
        },
    );
    let failed = k.run(1, "make test");
    // A command that fails is still a result the model reads.
    assert_eq!(failed.outcome, ToolOutcome::Ok);
    assert_eq!(
        text(&failed),
        "Exit code 101.\nOutput:\ntest a ... FAILED\n"
    );
    assert_eq!(meta(&failed, "exit_code"), Some(&Value::from(101u64)));
    assert_eq!(meta(&failed, "scope"), Some(&Value::from("f1")));
    assert_eq!(meta(&failed, "backend"), Some(&Value::from("host")));
    assert_eq!(meta(&failed, "path"), Some(&Value::from("Design")));
    assert_eq!(meta(&failed, "processes"), Some(&Value::Array(Vec::new())));
    assert_eq!(text(&k.run(2, "true")), "Exit code 0. No output.");
    assert_eq!(
        text(&k.run(3, "nope --x")),
        "Exit code 127.\nOutput:\nsh: nope: command not found\n"
    );
}

#[test]
fn a_command_past_its_wait_is_a_process_read_for_new_output_and_stopped() {
    let k = kit();
    k.exec.on("make serve", stays());
    let started = k.run(1, "make serve");
    assert_eq!(
        text(&started),
        "Still running after 10 s, as process p1. Read more with process_read; end it with process_stop.\nOutput so far:\nlistening\n"
    );
    assert_eq!(meta(&started, "process"), Some(&Value::from("p1")));
    assert_eq!(meta(&started, "exit_code"), None);
    let listed = Value::Array(vec![Value::object([
        ("process", Value::from("p1")),
        ("command", Value::from("make serve")),
    ])]);
    assert_eq!(meta(&started, "processes"), Some(&listed));

    let p1 = args([("process", "p1")]);
    let a = k.access("process_read", &p1, &cx("s1", 2)).unwrap();
    assert_eq!(a.scope, folder("f1", "Design"));
    assert_eq!(a.preview[1].value, "make serve");
    let read = k.call("process_read", &p1, &cx("s1", 2));
    assert_eq!(
        text(&read),
        "Process p1 is still running.\nNew output:\nGET /\n"
    );
    let read = k.go("process_read", &p1, &cx("s1", 3));
    assert_eq!(
        text(&read),
        "Process p1 is still running.\nNew output:\nGET /about\n"
    );
    let read = k.go("process_read", &p1, &cx("s1", 4));
    assert_eq!(text(&read), "Process p1 is still running. No new output.");
    assert_eq!(meta(&read, "processes"), Some(&listed));

    let stopped = k.go("process_stop", &p1, &cx("s1", 5));
    assert_eq!(text(&stopped), "Stopped process p1. No new output.");
    assert_eq!(meta(&stopped, "processes"), Some(&Value::Array(Vec::new())));
    assert_eq!(k.exec.stops(), [(SessionId::from("s1"), "p1".to_owned())]);
    assert_eq!(k.exec.alive(), 0);
    let gone = k.go("process_read", &p1, &cx("s1", 6));
    assert_eq!(code(&gone), Some("shell.unknown_process"));
    assert_eq!(
        text(&gone),
        "There is no process p1. No process is running in this chat."
    );
}

#[test]
fn a_process_that_ends_says_so_with_its_last_output() {
    let k = kit();
    k.exec.on(
        "make",
        Step::Stay {
            first: String::new(),
            later: vec!["cc main.c\n".into(), "done\n".into()],
            exit: Some(2),
        },
    );
    assert_eq!(
        text(&k.run(1, "make")),
        "Still running after 10 s, as process p1. Read more with process_read; end it with process_stop. No output yet."
    );
    let p1 = args([("process", "p1")]);
    k.go("process_read", &p1, &cx("s1", 2));
    let last = k.go("process_read", &p1, &cx("s1", 3));
    assert_eq!(
        text(&last),
        "Process p1 ended with exit code 2.\nNew output:\ndone\n"
    );
    assert_eq!(
        code(&k.go("process_stop", &p1, &cx("s1", 4))),
        Some("shell.unknown_process")
    );
}

#[test]
fn a_stop_gives_the_output_nobody_read() {
    let k = kit();
    k.exec.on("make serve", stays());
    k.run(1, "make serve");
    let stopped = k.go("process_stop", &args([("process", "p1")]), &cx("s1", 2));
    assert_eq!(text(&stopped), "Stopped process p1.\nLast output:\nGET /\n");
}

#[test]
fn a_fifth_process_in_one_session_is_refused() {
    let k = kit();
    k.exec.on("make serve", stays());
    for n in 0..PROCESS_MAX as u32 {
        assert!(meta(&k.run(n, "make serve"), "process").is_some());
    }
    let fifth = k.run(9, "make serve");
    assert_eq!(code(&fifth), Some("shell.too_many"));
    assert_eq!(
        text(&fifth),
        "Four commands are already running: p1, p2, p3, p4. Stop one first."
    );
    assert_eq!(k.exec.alive(), PROCESS_MAX);
    // The list names them, so the model can pick one to stop.
    let unknown = k.go("process_read", &args([("process", "p7")]), &cx("s1", 10));
    assert_eq!(
        text(&unknown),
        "There is no process p7. Running here: p1, p2, p3, p4."
    );
    // Another session has its own four.
    let other = k.go("run_command", &run_in("make serve"), &cx("s2", 1));
    assert_eq!(meta(&other, "process"), Some(&Value::from("p1")));
    // A process is its session's alone.
    let theirs = k.go("process_stop", &args([("process", "p2")]), &cx("s2", 2));
    assert_eq!(code(&theirs), Some("shell.unknown_process"));
}

#[test]
fn a_command_that_cannot_be_confined_does_not_run() {
    let k = kit();
    k.exec.unconfined(true);
    let done = k.run(1, "ls");
    assert_eq!(code(&done), Some("shell.unconfined"));
    assert_eq!(done.outcome, ToolOutcome::Error);
    assert!(k.exec.ran().is_empty());
}

#[test]
fn a_command_past_the_hard_limit_ends_as_a_timeout() {
    let k = kit();
    k.exec.on(
        "sleep 9999",
        Step::Timeout {
            output: "tick\n".into(),
        },
    );
    let done = k.run(1, "sleep 9999");
    assert_eq!(done.outcome, ToolOutcome::Timeout);
    assert_eq!(code(&done), Some("tool.timeout"));
    assert!(text(&done).ends_with("Output:\ntick\n"));
    assert_eq!(k.exec.alive(), 0);
}

#[test]
fn a_backend_failure_is_the_result_with_its_code() {
    let k = kit();
    let e = ExecError::new("files.not_found", "There is no folder Design/site.");
    k.exec.on("ls", Step::Fail(e));
    let done = k.run(1, "ls");
    assert_eq!(code(&done), Some("files.not_found"));
    assert_eq!(text(&done), "There is no folder Design/site.");
}

#[test]
fn long_output_fits_the_cap_with_its_head_and_tail() {
    let k = kit();
    let lines: String = (0..2000).map(|n| format!("line {n}\n")).collect();
    k.exec.on(
        "seq",
        Step::Exit {
            code: 0,
            output: lines.clone(),
        },
    );
    k.exec.on(
        "tail -f log",
        Step::Stay {
            first: lines.clone(),
            later: vec![lines],
            exit: None,
        },
    );
    for cap in [None, Some(0), Some(1024), Some(2048), Some(16 * 1024)] {
        let limit = cap.unwrap_or(8 * 1024).max(1024);
        let c = |n| ToolCtx {
            result_cap: cap,
            turn: None,
            asker: None,
            approved: false,
            ..cx("s9", n)
        };
        let done = k.go("run_command", &run_in("seq"), &c(1));
        let t = text(&done);
        assert!(t.len() <= limit, "{cap:?}: {}", t.len());
        assert!(t.starts_with("Exit code 0.\nOutput:\nline 0\n"));
        assert!(t.ends_with("line 1999\n"));
        assert!(t.contains(" bytes left out here. Send long output to a file and read that.]"));
        let started = k.go("run_command", &run_in("tail -f log"), &c(2));
        assert!(text(&started).len() <= limit);
        let p = started
            .meta
            .as_ref()
            .unwrap()
            .get("process")
            .unwrap()
            .clone();
        let p = Value::object([("process", p)]);
        assert!(text(&k.go("process_read", &p, &c(3))).len() <= limit);
        assert!(text(&k.go("process_stop", &p, &c(4))).len() <= limit);
    }
}

#[test]
fn a_call_that_was_not_resolved_does_not_run() {
    let k = kit();
    let done = k.call("run_command", &run_in("ls"), &cx("s1", 1));
    assert_eq!(code(&done), Some("tool.unresolved"));
    // Resolved for one app, run for another.
    k.access("run_command", &run_in("ls"), &cx("s1", 2))
        .unwrap();
    let other = ToolCtx {
        app: AppId::from("docs"),
        ..cx("s1", 2)
    };
    assert_eq!(
        code(&k.call("run_command", &run_in("ls"), &other)),
        Some("tool.unresolved")
    );
    // A call runs once on what was resolved for it.
    k.access("run_command", &run_in("ls"), &cx("s1", 3))
        .unwrap();
    assert_eq!(
        k.call("run_command", &run_in("ls"), &cx("s1", 3)).outcome,
        ToolOutcome::Ok
    );
    assert_eq!(
        code(&k.call("run_command", &run_in("ls"), &cx("s1", 3))),
        Some("tool.unresolved")
    );
    assert_eq!(k.exec.ran().len(), 1);
}
