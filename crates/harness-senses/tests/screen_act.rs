// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_act`: by element, the ladder to the front and its gate, drags,
//! opening an app, and an action that changed nothing.

mod support;

use harness_core::kits::computer_errors::{BUSY_PERSON, NOT_FOUND, OUT_OF_BOUNDS};
use harness_core::Value;
use harness_senses::screen::fake::{Effect, Win};
use harness_senses::screen::ScreenAction;
use support::*;

fn act(pairs: &[(&str, &str)]) -> Value {
    input(&pairs.iter().map(|(k, v)| (*k, s(v))).collect::<Vec<_>>())
}

fn items(a: &harness_core::access::Access) -> Vec<(String, String)> {
    a.preview
        .iter()
        .map(|i| (i.label.clone(), i.value.clone()))
        .collect()
}

fn pair(l: &str, v: &str) -> (String, String) {
    (l.into(), v.into())
}

// T-CMP-16-1
#[test]
fn click_by_element_reports_route_and_diff() {
    let row = vec!["  row \"Eggs\"".to_owned()];
    let b = bed(scene().effect(
        NOTES,
        "button \"New\"",
        ScreenAction::Click,
        Effect::Add(row),
    ));
    b.run("screen_read", input(&[]));
    let card = b
        .ask("screen_act", act(&[("action", "click"), ("ref", "e1")]))
        .unwrap();
    let want = vec![
        pair("App", "Notes (org.example.notes)"),
        pair("Window", "Shopping"),
        pair("Element", "button \"New\""),
        pair("Action", "Click"),
        pair("Route", "by element"),
    ];
    assert_eq!(items(&card), want);
    let done = b.call(
        "screen_act",
        act(&[("action", "click"), ("ref", "e1")]),
        true,
    );
    let want = [
        "Clicked button \"New\" (by element).",
        FIRST,
        "Changes in Notes \"Shopping\": 1 added, 0 changed, 0 removed.",
        "+ row \"Eggs\" [ref=e3]",
    ];
    assert_eq!(text(&done), want.join("\n"));
    assert_eq!(meta(&done, "route"), Some(&Value::from("by element")));
    assert_eq!(meta(&done, "ran"), Some(&Value::from(1_u64)));
    assert_eq!(b.desk.sent().len(), 1);
}

// T-CMP-16-2
#[test]
fn select_unknown_option_lists_options() {
    let win = Win::new(
        app("org.example.paint", "Paint"),
        "Canvas",
        &["popup \"Colour\" = \"Red\""],
    );
    let b = bed(scene()
        .window(win)
        .front("org.example.paint")
        .options("popup \"Colour\"", &["Red", "Green"]));
    b.run("screen_read", input(&[]));
    let done = b.run(
        "screen_act",
        act(&[("action", "select"), ("ref", "e1"), ("text", "Blue")]),
    );
    assert_eq!(code(&done), Some(NOT_FOUND));
    assert_eq!(text(&done), "No option \"Blue\". Options: Red, Green.");
    let ok = b.run(
        "screen_act",
        act(&[("action", "select"), ("ref", "e1"), ("text", "green")]),
    );
    assert!(
        text(&ok).starts_with("Selected \"green\" in popup \"Colour\" (by element)."),
        "{}",
        text(&ok)
    );
}

// T-CMP-17-2
#[test]
fn front_step_waits_for_quiet_input() {
    let line = "button \"New\"";
    let b = bed(scene()
        .no_action(line)
        .ignores_background(line)
        .person_input(&[100, 300]));
    b.desk.advance(400);
    b.run("screen_read", input(&[]));
    let card = b
        .ask("screen_act", act(&[("action", "click"), ("ref", "e1")]))
        .unwrap();
    assert!(items(&card).contains(&pair("Route", "may bring the app to the front")));
    assert!(items(&card).contains(&pair("Warning", "This may bring Notes to the front.")));
    let done = b.call(
        "screen_act",
        act(&[("action", "click"), ("ref", "e1")]),
        true,
    );
    assert!(
        text(&done).starts_with("Clicked button \"New\" (in front)."),
        "{}",
        text(&done)
    );
    assert_eq!(b.desk.front_step_at(), Some(800));
    assert_eq!(b.desk.front_app(), NOTES);
}

// T-CMP-17-3
#[test]
fn busy_person_after_two_seconds() {
    let line = "button \"New\"";
    let b = bed(scene()
        .no_action(line)
        .ignores_background(line)
        .person_every(100));
    b.run("screen_read", input(&[]));
    let done = b.run("screen_act", act(&[("action", "click"), ("ref", "e1")]));
    assert_eq!(code(&done), Some(BUSY_PERSON));
    assert_eq!(
        text(&done),
        "You were using the computer, so nothing was sent. Try again in a moment."
    );
    assert_eq!(b.desk.now_ms(), 2_000);
    assert!(b.desk.sent().is_empty());
}

// T-CMP-18-3
#[test]
fn drag_ends_must_share_a_window() {
    let mail = Win::new(app(MAIL, "Mail"), "Inbox", &["button \"Send\""]);
    let notes = Win::new(
        app(NOTES, "Notes"),
        "Shopping",
        &["button \"New\"", "textbox \"Title\""],
    );
    let b = bed(harness_senses::screen::fake::ScriptedDesktop::new()
        .window(notes)
        .window(mail));
    b.run("screen_read", input(&[]));
    b.run("screen_read", input(&[("app", s("Mail"))]));
    let done = b.run(
        "screen_act",
        act(&[("action", "drag"), ("ref", "e1"), ("to", "e2")]),
    );
    assert_eq!(code(&done), Some(OUT_OF_BOUNDS));
    assert_eq!(
        text(&done),
        "Both ends of a drag must be in the same window."
    );
    let no_end = b.run("screen_act", act(&[("action", "drag"), ("ref", "e1")]));
    assert_eq!(text(&no_end), "drag needs to.");
    assert!(b.desk.sent().is_empty());
}

// T-CMP-23-1
#[test]
fn open_starts_in_background() {
    let b = bed(scene().installed(app("org.example.maps", "Maps")));
    let card = b
        .ask("screen_act", act(&[("action", "open"), ("text", "Maps")]))
        .unwrap();
    let want = vec![
        pair("App", "Maps (org.example.maps)"),
        pair("Action", "Open Maps"),
    ];
    assert_eq!(items(&card), want);
    let done = b.call(
        "screen_act",
        act(&[("action", "open"), ("text", "Maps")]),
        true,
    );
    assert!(
        text(&done).starts_with("Opened Maps (in the background).\n"),
        "{}",
        text(&done)
    );
    assert_eq!(b.desk.front_app(), NOTES);
    assert!(b.desk.running("org.example.maps"));
    let again = b.run("screen_act", act(&[("action", "open"), ("text", "Notes")]));
    assert_eq!(text(&again), "Notes is already open.");
    assert!(again.error.is_none());
    assert_eq!(b.desk.sent().len(), 1);
}

// T-CMP-25-4
#[test]
fn no_change_after_action_is_reported_plainly() {
    let b = bed(scene());
    b.run("screen_read", input(&[]));
    let done = b.run("screen_act", act(&[("action", "click"), ("ref", "e1")]));
    assert_eq!(
        text(&done),
        "Clicked button \"New\" (by element).\nNothing changed on screen."
    );
    assert_eq!(meta(&done, "untrusted"), Some(&Value::from(false)));
}
