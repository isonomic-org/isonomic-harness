// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `web_search`: what a result prints and what the provider is asked.

mod web_common;

use harness_core::*;
use web_common::{code_of, cx, text, world};

// T-WEB-10-1
#[test]
fn search_prints_three_lines_per_result_with_the_date() {
    let hit = (
        "Rust 1.90",
        "https://blog.example/rust",
        "Released  today.",
        Some("2026-11-30"),
    );
    let w = world(&[hit]);
    let input = Value::object([("query", Value::from("rust release"))]);
    let done = w.run("web_search", &input, &cx("c1", Some(4096), 0));
    assert_eq!(code_of(&done), None);
    assert_eq!(
        text(&done),
        "1. Rust 1.90\n   https://blog.example/rust\n   Released today. (2026-11-30)\n"
    );
}

// T-WEB-10-3
#[test]
fn unknown_recent_is_refused() {
    let w = world(&[("X", "https://x.example/", "x", None)]);
    let input = Value::object([
        ("query", Value::from("x")),
        ("recent", Value::from("fortnight")),
    ]);
    let done = w.run("web_search", &input, &cx("c1", None, 0));
    assert_eq!(code_of(&done), Some("tool.input"));
    assert_eq!(text(&done), "recent is day, week, month or year.");
    assert!(w.search.calls().is_empty());
}
