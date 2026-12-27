// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the browser kit refuses: another session's stored values, an
//! address that is not the web's, an action and a view that do not
//! exist.

mod browser_common;

use browser_common::{code_of, text, world};
use harness_core::SessionId;
use harness_toolkit::browser::{Doc, Surface};
use harness_toolkit::files::contract::wait;

// T-WEB-14-4
#[test]
fn nothing_stored_survives_into_another_session() {
    let w = world();
    let url = "https://s.example/";
    w.surface
        .serve(url, Doc::new("Store").stores("k=1").shows_storage());
    let (a, b) = (SessionId::from("a"), SessionId::from("b"));
    let first = wait(w.surface.open(&a, url, None)).expect("opens");
    assert!(first.text.contains("k=1"), "the page stored and read it");
    wait(w.surface.forget(std::slice::from_ref(&a)));
    // The page of the next session stores its own value; only that one
    // shows, never the forgotten session's.
    w.surface.serve(url, Doc::new("Store").shows_storage());
    let second = wait(w.surface.open(&b, url, None)).expect("opens");
    assert!(!second.text.contains("k=1"), "{}", second.text);
}

// T-WEB-21-4
#[test]
fn only_web_addresses_open() {
    let w = world();
    for url in [
        "file:///etc/passwd",
        "data:text/html,x",
        "javascript:alert(1)",
    ] {
        let done = w.run("page_open", &[("url", url)], url);
        assert_eq!(code_of(&done), Some("tool.input"), "{url}");
        assert_eq!(text(&done), "Only web addresses (https) can be opened.");
    }
    assert!(w.surface.pages(&SessionId::from("s1")).is_empty());
}

fn open_one() -> browser_common::World {
    let w = world();
    w.surface
        .serve("https://shop.example/", Doc::new("Shop").button("Go", None));
    let done = w.run("page_open", &[("url", "https://shop.example/")], "o");
    assert_eq!(code_of(&done), None);
    w
}

// T-WEB-34-1
#[test]
fn evaluate_is_not_an_action() {
    let w = open_one();
    let input = [
        ("page", "p1"),
        ("action", "evaluate"),
        ("text", "document.cookie"),
    ];
    let done = w.run("page_act", &input, "a");
    assert_eq!(code_of(&done), Some("tool.input"));
    let said = text(&done);
    assert!(
        said.starts_with("action is click, type, select, submit, press, hover"),
        "{said}"
    );
    assert!(!said.contains("evaluate"));
}

// T-WEB-36-1
#[test]
fn cookies_is_not_a_view() {
    let w = open_one();
    for view in ["cookies", "picture", "requests"] {
        let done = w.run("page_read", &[("page", "p1"), ("show", view)], view);
        assert_eq!(code_of(&done), Some("tool.input"));
        assert_eq!(text(&done), "show is page, controls, text or console.");
    }
}
