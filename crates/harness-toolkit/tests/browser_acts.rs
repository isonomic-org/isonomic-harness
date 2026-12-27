// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The input rules of `page_act` and settling on a page that never
//! rests.

mod browser_common;

use browser_common::{args, code_of, text, world};
use harness_toolkit::browser::{act_input, Action, Doc, SETTLE_MS};

// T-WEB-17-2
#[test]
fn press_takes_one_named_key() {
    let chord = act_input(&args(&[
        ("page", "p1"),
        ("action", "press"),
        ("text", "Control+A"),
    ]));
    let e = chord.expect_err("a combination is no key");
    assert_eq!(e.code, "tool.input");
    assert!(
        e.message.starts_with("press takes one key:"),
        "{}",
        e.message
    );
    let key = act_input(&args(&[
        ("page", "p1"),
        ("action", "press"),
        ("text", "Escape"),
    ]));
    let key = key.expect("one key passes");
    assert_eq!((key.action, key.text.as_str()), (Action::Press, "Escape"));
}

// T-WEB-18-3
#[test]
fn wait_needs_no_ref_and_parses_gone() {
    let input = args(&[
        ("page", "p1"),
        ("action", "wait"),
        ("text", "gone: Loading"),
    ]);
    let checked = act_input(&input).expect("a wait needs no ref");
    assert_eq!(checked.action, Action::Wait);
    assert_eq!(checked.element, None);
    assert_eq!(checked.wait, Some(("Loading".to_owned(), true)));
}

// T-WEB-18-4
#[test]
fn settle_returns_at_the_bound_on_a_page_that_never_rests() {
    let w = world();
    let doc = Doc::new("Ticker").button("Refresh", None).restless();
    w.surface.serve("https://ticker.example/", doc);
    assert_eq!(
        code_of(&w.run("page_open", &[("url", "https://ticker.example/")], "o")),
        None
    );
    let start = w.surface.now();
    let done = w.run(
        "page_act",
        &[("page", "p1"), ("ref", "e1"), ("action", "click")],
        "a",
    );
    assert_eq!(code_of(&done), None, "{}", text(&done));
    assert_eq!(w.surface.now() - start, SETTLE_MS);
    let out = text(&done);
    let head = out.lines().nth(1).expect("the page line");
    assert!(head.ends_with("(still loading)"), "{out}");
}
