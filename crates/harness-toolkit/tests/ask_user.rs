// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `ask_user` and its limits (AGT-14).

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::AskUser;
use harness_tools::{Tool, ToolCtx, ToolOutput};

fn poll<T>(f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut f = f;
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("ask_user is ready at once"),
    }
}

fn call(input: &Value) -> ToolOutput {
    let cx = ToolCtx {
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
        session: SessionId::from("ses_a"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 0,
        child: None,
    };
    poll(AskUser.call(input, &cx))
}

fn asked(prompt: &str, options: &[&str]) -> Value {
    let options = options.iter().map(|o| Value::from(*o)).collect();
    Value::object([
        ("prompt", Value::from(prompt)),
        ("options", Value::Array(options)),
    ])
}

fn error_of(out: ToolOutput) -> (String, String) {
    let ToolOutput::Done(d) = out else {
        panic!("expected an error result")
    };
    assert_eq!(d.outcome, ToolOutcome::Error);
    let text = d.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.clone()),
        _ => None,
    });
    (d.error.map(|e| e.code).unwrap_or_default(), text.collect())
}

// T-AGT-14-1
#[test]
fn ask_user_option_count_is_two_to_five() {
    let names = ["a.md", "b.md", "c.md", "d.md", "e.md", "f.md"];
    for n in [1, 6] {
        let (code, text) = error_of(call(&asked("Which file?", &names[..n])));
        assert_eq!(code, "tool.input");
        assert_eq!(text, "Give 2 to 5 options, or none.");
    }
    for n in [2, 5] {
        let ToolOutput::Ask(q) = call(&asked("Which file?", &names[..n])) else {
            panic!("expected a question")
        };
        let ids: Vec<String> = q.options.iter().map(|c| c.id.clone()).collect();
        let want: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
        assert_eq!(ids, want);
    }
}

#[test]
fn the_question_and_its_options_are_bounded() {
    let cases = [
        (asked("  ", &[]), "ask_user needs a `prompt`."),
        (
            asked(&"q".repeat(501), &[]),
            "prompt is at most 500 characters.",
        ),
        (
            asked("Which?", &["a", " "]),
            "An option is 1 to 80 characters.",
        ),
        (
            asked("Which?", &["a", &"o".repeat(81)]),
            "An option is 1 to 80 characters.",
        ),
    ];
    for (input, want) in cases {
        assert_eq!(
            error_of(call(&input)),
            ("tool.input".to_owned(), want.into())
        );
    }
    let ToolOutput::Ask(q) = call(&asked(&"q".repeat(500), &[])) else {
        panic!("500 characters is allowed")
    };
    assert!(q.options.is_empty() && q.free_text);
}

#[test]
fn free_text_is_off_only_with_options() {
    let mut input = asked("Which?", &["a", "b"]);
    if let Value::Object(m) = &mut input {
        m.insert("free_text".into(), Value::Bool(false));
    }
    let ToolOutput::Ask(q) = call(&input) else {
        panic!("expected a question")
    };
    assert!(!q.free_text);
    let ToolOutput::Ask(q) = call(&Value::object([
        ("prompt", Value::from("Which?")),
        ("free_text", Value::Bool(false)),
    ])) else {
        panic!("expected a question")
    };
    assert!(q.free_text);
}
