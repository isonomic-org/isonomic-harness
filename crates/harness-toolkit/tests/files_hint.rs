// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a missed `find` is told, and placeholder lines.

mod files_common;

use files_common::*;

// T-FIL-17-1
#[test]
fn already_applied_edit_says_so() {
    let b = bench();
    b.fs.put("f1", "a.rs", "let total = compute(a, b);\n");
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/a.rs","find":"let total = compute(a);","replace":"let total = compute(a, b);"}"#,
    );
    assert_eq!(got.code(), "files.no_match");
    assert_eq!(
        got.text,
        "find matched nowhere in Design/a.rs. replace is already in the file; the edit may already be applied."
    );
}

// T-FIL-17-2
#[test]
fn closest_lines_are_shown_numbered() {
    let b = bench();
    b.fs.put("f1", "a.txt", "alpha\nbeta one\ngamma two\ndelta\n");
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/a.txt","find":"beta one\ngamma 2","replace":"x"}"#,
    );
    assert_eq!(got.code(), "files.no_match");
    assert_eq!(
        got.text,
        "find matched nowhere in Design/a.txt. The closest lines are:\n2: beta one\n3: gamma two\n"
    );
}

// T-FIL-17-3
#[test]
fn too_few_agreeing_lines_give_no_closest_lines() {
    let b = bench();
    b.fs.put("f1", "a.txt", "one\ntwo\nthree\n");
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/a.txt","find":"one\nxx\nyy\nzz","replace":"q"}"#,
    );
    assert_eq!(got.code(), "files.no_match");
    assert_eq!(
        got.text,
        "find matched nowhere in Design/a.txt. Copy it from the file."
    );
}

// T-FIL-18-1
#[test]
fn a_rest_of_code_line_is_refused() {
    let b = bench();
    let got = b.run(
        "write_file",
        r#"{"path":"Design/a.rs","text":"fn a() {}\n// ... rest of code ...\n"}"#,
    );
    assert_eq!(got.code(), "files.placeholder");
    assert_eq!(
        got.text,
        "Line 2 of text stands for omitted content. Give the full text, or use edit_file for a small change."
    );
    assert_eq!(b.fs.get("f1", "a.rs"), None);
}

// T-FIL-18-2
#[test]
fn a_placeholder_already_in_find_is_allowed() {
    let b = bench();
    b.fs.put("f1", "a.py", "# rest of file ...\n");
    let got = b.run(
        "edit_file",
        r##"{"path":"Design/a.py","find":"# rest of file ...","replace":"# rest of file ...\nx = 1"}"##,
    );
    got.ok();
    assert_eq!(
        b.fs.get("f1", "a.py").as_deref(),
        Some("# rest of file ...\nx = 1\n")
    );
}

// T-FIL-18-3
#[test]
fn an_ordinary_ellipsis_is_not_a_placeholder() {
    let b = bench();
    let got = b.run(
        "write_file",
        r#"{"path":"Design/a.js","text":"print('loading...')\n// wait for the rest of the data...\n"}"#,
    );
    assert_eq!(got.ok(), "Created Design/a.js (56 bytes).");
}
