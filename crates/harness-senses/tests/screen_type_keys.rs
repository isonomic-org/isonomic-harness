// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Typing and keys: secure input, line breaks in apps that run code, the
//! length limit, a field that does not take the text, unknown keys.

mod support;

use harness_core::kits::computer_errors::{BAD_KEY, SECRET_FIELD, TOO_LONG};
use harness_core::Value;
use support::*;

fn act(pairs: &[(&str, &str)]) -> Value {
    input(&pairs.iter().map(|(k, v)| (*k, s(v))).collect::<Vec<_>>())
}

// T-CMP-09-4
#[test]
fn secure_input_blocks_typing_everywhere() {
    let b = bed(scene().secure_input(true));
    b.run("screen_read", input(&[]));
    for a in [
        act(&[("action", "type"), ("ref", "e2"), ("text", "x")]),
        act(&[("action", "key"), ("text", "cmd+s")]),
    ] {
        let done = b.run("screen_act", a);
        assert_eq!(code(&done), Some(SECRET_FIELD));
        assert_eq!(
            text(&done),
            "A password field has the keyboard. Nothing was sent."
        );
    }
    b.run("screen_read", input(&[("app", s("Mail"))]));
    let mail = b.run("screen_act", act(&[("action", "type"), ("text", "hi")]));
    assert_eq!(code(&mail), Some(SECRET_FIELD));
    assert!(b.desk.sent().is_empty());
}

// T-CMP-20-1
#[test]
fn type_removes_line_breaks_in_code_apps() {
    let b = bed(scene().code_app(NOTES));
    b.run("screen_read", input(&[]));
    let typing = act(&[("action", "type"), ("ref", "e2"), ("text", "ls\nrm x")]);
    let card = b.ask("screen_act", typing.clone()).unwrap();
    assert!(card
        .preview
        .iter()
        .any(|i| i.value == "This app can run commands."));
    let done = b.call("screen_act", typing, true);
    let t = text(&done);
    assert!(t.starts_with("Typed 7 characters into textbox \"Title\" (by paste).\nLine breaks were left out; use key return to submit.\n"), "{t}");
    assert_eq!(
        b.desk.value(NOTES, "textbox \"Title\"").as_deref(),
        Some("ls rm x")
    );
}

// T-CMP-20-2
#[test]
fn type_over_2000_characters_is_too_long() {
    let b = bed(scene());
    b.run("screen_read", input(&[]));
    let long = "a".repeat(2_001);
    let done = b.run(
        "screen_act",
        act(&[("action", "type"), ("ref", "e2"), ("text", &long)]),
    );
    assert_eq!(code(&done), Some(TOO_LONG));
    assert_eq!(text(&done), "Type at most 2000 characters at a time.");
    let fits = "a".repeat(2_000);
    assert!(b
        .ask(
            "screen_act",
            act(&[("action", "type"), ("ref", "e2"), ("text", &fits)])
        )
        .is_ok());
}

// T-CMP-20-4
#[test]
fn type_reports_read_back_mismatch() {
    let b = bed(scene().keeps_value("textbox \"Title\"", "hel"));
    b.run("screen_read", input(&[]));
    let done = b.run(
        "screen_act",
        act(&[("action", "type"), ("ref", "e2"), ("text", "hello")]),
    );
    let t = text(&done);
    assert!(
        t.starts_with(
            "Typed 5 characters into textbox \"Title\" (by element).\nThe field shows: \"hel\"\n"
        ),
        "{t}"
    );
}

// T-CMP-21-3
#[test]
fn unknown_key_is_bad_key_not_text() {
    let b = bed(scene());
    b.run("screen_read", input(&[]));
    let done = b.run("screen_act", act(&[("action", "key"), ("text", "banana")]));
    assert_eq!(code(&done), Some(BAD_KEY));
    assert_eq!(text(&done), "\"banana\" is not a key.");
    let media = b.run(
        "screen_act",
        act(&[("action", "key"), ("text", "volume_up")]),
    );
    assert_eq!(code(&media), Some(BAD_KEY));
    let two = b.run("screen_act", act(&[("action", "key"), ("text", "a+b")]));
    assert_eq!(text(&two), "One key per chord.");
    assert!(b.desk.sent().is_empty());
}
