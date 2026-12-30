// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `clipboard_read`, `screen_wait` and `screen_point`.

mod support;

use harness_core::kits::computer_errors::{SECRET_CLIP, TOO_LONG};
use harness_core::Value;
use harness_senses::screen::Clip;
use support::*;

// T-CMP-24-2
#[test]
fn clipboard_read_header_and_text() {
    let b = bed_with(
        scene().clipboard(Clip::Text("hello world".into())),
        clip_on(),
    );
    let done = b.run("clipboard_read", input(&[]));
    assert_eq!(
        text(&done),
        format!("{FIRST}\nClipboard (text, 11 characters):\nhello world")
    );
    assert_eq!(meta(&done, "characters"), Some(&Value::from(11_u64)));
    let picture = bed_with(
        scene().clipboard(Clip::Other(vec!["a picture".into()])),
        clip_on(),
    );
    let t = text(&picture.run("clipboard_read", input(&[])));
    assert_eq!(t, "The clipboard holds no text. It holds a picture.");
    let secret = bed_with(
        scene().clipboard(Clip::Text("hunter2".into())).concealed(),
        clip_on(),
    );
    let done = secret.run("clipboard_read", input(&[]));
    assert_eq!(code(&done), Some(SECRET_CLIP));
    assert!(!text(&done).contains("hunter2"));
}

fn clip_on() -> harness_senses::screen::ComputerSettings {
    harness_senses::screen::ComputerSettings {
        clipboard_read: true,
        ..Default::default()
    }
}

// T-CMP-25-1
#[test]
fn screen_wait_finds_text_when_it_appears() {
    let b = bed(scene().gains_line(NOTES, 1_200, "  status \"Saved\""));
    b.run("screen_read", input(&[]));
    let done = b.run(
        "screen_wait",
        input(&[("text", s("saved")), ("seconds", Value::from(5_u64))]),
    );
    let want = format!("Found after 1.2 s:\n{FIRST}\nstatus \"Saved\"");
    assert_eq!(text(&done), want);
    assert_eq!(meta(&done, "met"), Some(&Value::from(true)));
    assert_eq!(b.desk.now_ms(), 1_200);
    let gone = b.run(
        "screen_wait",
        input(&[("text", s("2 items")), ("gone", Value::from(true))]),
    );
    assert_eq!(text(&gone), "Still there after 5 s.");
}

// T-CMP-25-2
#[test]
fn screen_wait_not_found_is_not_an_error() {
    let b = bed(scene());
    let done = b.run(
        "screen_wait",
        input(&[
            ("text", s("Done")),
            ("seconds", Value::from(3_u64)),
            ("app", s("Notes")),
        ]),
    );
    assert_eq!(text(&done), "Not found after 3 s.");
    assert!(done.error.is_none());
    assert_eq!(
        text(&b.run("screen_wait", input(&[("seconds", Value::from(2_u64))]))),
        "Waited 2 s."
    );
    let long = b.run("screen_wait", input(&[("seconds", Value::from(31_u64))]));
    assert_eq!(text(&long), "Wait at most 30 seconds.");
    let gone = b.run("screen_wait", input(&[("gone", Value::from(true))]));
    assert_eq!(text(&gone), "gone needs text.");
}

// T-CMP-29-2
#[test]
fn screen_point_result_and_label_limit() {
    let b = bed(scene());
    b.run("screen_read", input(&[]));
    let done = b.run(
        "screen_point",
        input(&[("ref", s("e1")), ("label", s("Start here"))]),
    );
    assert_eq!(text(&done), "Pointed at button \"New\".");
    assert_eq!(meta(&done, "untrusted"), Some(&Value::from(false)));
    assert_eq!(b.desk.marks(), vec!["Start here".to_owned()]);
    let long = "x".repeat(81);
    let refused = b.run(
        "screen_point",
        input(&[("ref", s("e1")), ("label", s(&long))]),
    );
    assert_eq!(code(&refused), Some(TOO_LONG));
    let bad = b.run("screen_point", input(&[("ref", s("New"))]));
    assert_eq!(text(&bad), "ref looks like e7.");
    let stale = b.run("screen_point", input(&[("ref", s("e9"))]));
    assert_eq!(text(&stale), "Read the window again: it changed.");
    assert!(b.desk.sent().is_empty());
}
