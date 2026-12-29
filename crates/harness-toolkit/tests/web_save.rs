// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `save_url` at the tool: a path that names a file is refused before
//! any request.

mod web_common;

use harness_core::*;
use web_common::{code_of, cx, text, world};

// T-WEB-13-4
#[test]
fn existing_path_is_refused_before_any_request() {
    let w = world(&[]);
    w.files.put_hollow("reports", "report.pdf", 10);
    let input = Value::object([
        ("url", Value::from("https://files.example/report.pdf")),
        ("path", Value::from("Reports/report.pdf")),
    ]);
    let done = w.run("save_url", &input, &cx("c1", None, 0));
    assert_eq!(code_of(&done), Some("files.exists"));
    assert_eq!(
        text(&done),
        "Reports/report.pdf exists already. Give a new file name."
    );
    assert!(w.web.lookups().is_empty());
    assert!(w.web.connections().is_empty());
}

#[test]
fn what_is_not_read_as_text_points_to_save_url() {
    let w = world(&[]);
    w.web
        .serve_raw("https://files.example/a.png", Some("image/png"), 100, true);
    w.web.serve_raw(
        "https://files.example/big",
        Some("text/plain"),
        6 << 20,
        true,
    );
    let done = w.read("https://files.example/a.png", &[], 0);
    assert_eq!(
        text(&done),
        "https://files.example/a.png is image/png, not text. Use save_url to keep it."
    );
    let done = w.read("https://files.example/big", &[], 0);
    assert_eq!(
        text(&done),
        "https://files.example/big is over 5 MiB. Use save_url to keep it."
    );
}
