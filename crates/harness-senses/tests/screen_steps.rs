// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_steps`: a batch stops at its first failing step, and holds at
//! most 8 steps and the turn's room.

mod support;

use harness_core::kits::computer_errors::{STALE_REF, TOO_MANY};
use harness_core::Value;
use harness_senses::screen::fake::Effect;
use harness_senses::screen::{ComputerSettings, ScreenAction};
use support::*;

fn steps(text: &str) -> Value {
    input(&[("steps", s(text))])
}

// T-CMP-30-3
#[test]
fn batch_stops_at_first_stale_step() {
    let gone = vec![
        "window \"Shopping\"".to_owned(),
        "  text \"Empty\"".to_owned(),
    ];
    let b = bed(scene().effect(
        NOTES,
        "button \"New\"",
        ScreenAction::Click,
        Effect::Replace(gone),
    ));
    b.run("screen_read", input(&[]));
    let card = b
        .ask("screen_steps", steps("click e1\ntype e2 Eggs"))
        .unwrap();
    let listed = card.preview.iter().find(|i| i.label == "Steps").unwrap();
    assert_eq!(
        listed.value,
        "1. Click button \"New\"\n2. Type \"Eggs\" into textbox \"Title\""
    );
    let done = b.call("screen_steps", steps("click e1\ntype e2 Eggs"), true);
    let t = text(&done);
    let head = "1 ok: Clicked button \"New\" (by element).\n2 failed: computer.stale_ref Read the window again: it changed.\nStopped at step 2 of 2.\n";
    assert!(t.starts_with(head), "{t}");
    assert!(
        t.contains("(whole window)\nwindow \"Shopping\"\n  text \"Empty\""),
        "{t}"
    );
    assert!(done.error.is_none());
    assert_eq!(
        meta(&done, "ran"),
        Some(&Value::from(2_u64)),
        "the failed step was sent"
    );
    assert_eq!(meta(&done, "failed_step"), Some(&Value::from(2_u64)));
    assert_eq!(meta(&done, "failed_code"), Some(&Value::from(STALE_REF)));
    assert_eq!(b.desk.sent().len(), 1);
    let fresh = bed(scene());
    fresh.run("screen_read", input(&[]));
    let stale = fresh.run("screen_steps", steps("click e1\nclick e7"));
    assert_eq!(text(&stale), "Step 2: Read the window again: it changed.");
}

// T-CMP-30-4
#[test]
fn nine_steps_is_too_many() {
    let b = bed(scene());
    b.run("screen_read", input(&[]));
    let nine = ["click e1"; 9].join("\n");
    let done = b.run("screen_steps", steps(&nine));
    assert_eq!(code(&done), Some(TOO_MANY));
    assert_eq!(text(&done), "At most 8 steps.");
    let small = bed_with(
        scene(),
        ComputerSettings {
            max_actions: 3,
            ..Default::default()
        },
    );
    small.run("screen_read", input(&[]));
    let five = ["click e1"; 5].join("\n");
    let done = small.run("screen_steps", steps(&five));
    assert_eq!(text(&done), "This turn has room for 3 more actions, not 5.");
    let open = small.run("screen_steps", steps("open Notes"));
    assert_eq!(text(&open), "Step 1: open cannot be in a batch.");
    assert!(small.desk.sent().is_empty());
}
