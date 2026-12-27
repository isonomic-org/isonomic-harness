// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text typed into a running shell is held to what a command is: the
//! floor refuses it and a deny rule names it, before any card and before
//! a byte is written.

mod shell_bench;
use harness_core::access::DenyRule;
use harness_core::*;
use harness_toolkit::shell::Step;
use shell_bench::*;

/// A session with `sh` running as p1, taking input.
fn typing_shell() -> (Bench, SessionId) {
    let b = bench();
    b.exec.on(
        "sh",
        Step::Prompt {
            first: "$ ".into(),
            replies: vec![("ls".into(), "notes.md\n$ ".into())],
            exit: None,
        },
    );
    let s = b.create(&b.a);
    b.run(&s, "sh", ",\"input\":true");
    (b, s)
}

fn last_code(b: &Bench, s: &SessionId) -> Option<String> {
    let r = b.m.log(s).into_iter().rev().find_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    r.and_then(|r| r.error).map(|e| e.code)
}

fn asked(b: &Bench, s: &SessionId) -> usize {
    let log = b.m.log(s).into_iter();
    log.filter(|e| matches!(e.event, Event::ApprovalRequest(_)))
        .count()
}

fn write(b: &Bench, s: &SessionId, text: &str) {
    let input = Value::object([("process", Value::from("p1")), ("text", Value::from(text))]);
    b.calls(s, "process_write", &serde_json::to_string(&input).unwrap());
}

#[test]
fn a_floored_command_typed_into_a_shell_is_refused_before_any_card() {
    let (b, s) = typing_shell();
    let cards = asked(&b, &s);
    for text in [
        "rm -rf ~",
        "echo hi\nsudo rm -rf /",
        "print('it\nshutdown -h now",
    ] {
        write(&b, &s, text);
        assert_eq!(
            last_code(&b, &s).as_deref(),
            Some("shell.forbidden"),
            "{text}"
        );
        let said = b.results(&s).pop().unwrap();
        assert!(said.starts_with("The assistant never runs this:"), "{said}");
    }
    assert_eq!(asked(&b, &s), cards, "no card was shown");
    assert!(b.exec.writes().is_empty(), "nothing was typed");
}

#[test]
fn a_deny_rule_names_the_commands_typed_into_a_shell() {
    for tool in ["process_write", "run_command"] {
        a_rule_on_refuses_typed_commands(tool);
    }
}

fn a_rule_on_refuses_typed_commands(tool: &str) {
    let (b, s) = typing_shell();
    let rule = DenyRule::new(tool, "git push*");
    b.m.grants.deny(&AppId::from("chat"), rule).unwrap();
    let cards = asked(&b, &s);
    for text in ["git push --force", "make && sudo git push origin"] {
        write(&b, &s, text);
        assert_eq!(
            last_code(&b, &s).as_deref(),
            Some("policy.denied"),
            "{text}"
        );
        let said = b.results(&s).pop().unwrap();
        assert_eq!(said, "A rule forbids this: git push*");
    }
    assert_eq!(asked(&b, &s), cards, "a rule is never asked");
    write(&b, &s, "ls");
    assert_eq!(
        asked(&b, &s),
        cards + 1,
        "other text asks as any write does"
    );
    assert!(b.exec.writes().is_empty());
}
