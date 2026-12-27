// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `list_dir` at depth, and the close names a missing path gets.

mod files_common;

use files_common::*;

// T-FIL-06-1
#[test]
fn depth_two_indents_children() {
    let b = bench();
    b.fs.put("f1", "a.md", "abc");
    b.fs.put("f1", "icons/x.svg", "12345");
    b.fs.put("f1", "icons/y.svg", "1234567");
    let got = b.run("list_dir", r#"{"path":"Design","depth":2}"#);
    assert_eq!(
        got.ok(),
        "Design:\na.md  3 bytes  1970-01-01 00:00\nicons/\n  x.svg  5 bytes  1970-01-01 00:00\n  y.svg  7 bytes  1970-01-01 00:00\n"
    );
}

// T-FIL-06-2
#[test]
fn depth_out_of_range_is_an_input_error() {
    let b = bench();
    let got = b.run("list_dir", r#"{"path":"Design","depth":4}"#);
    assert_eq!(got.code(), "tool.input");
    assert_eq!(got.text, "depth is 1, 2 or 3.");
}

/// The file names a listing shows.
fn names(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.contains(" byte"))
        .map(|l| l.trim().split("  ").next().unwrap_or("").to_owned())
        .collect()
}

// T-FIL-06-3
#[test]
fn nested_listing_continues_after_a_path() {
    let b = bench();
    for n in 0..40 {
        b.fs.put("f1", &format!("icons/f{n:02}.svg"), "x");
    }
    let first = b.run_cap("list_dir", r#"{"path":"Design","depth":2}"#, Some(1024));
    let text = first.ok().to_owned();
    let last = text.lines().last().unwrap_or("");
    assert!(last.contains("Call again with after = icons/f"), "{text}");
    let after = last.split("after = ").nth(1).unwrap().trim_end_matches('.');
    let after = after.split(" to go on").next().unwrap();
    let json = format!(r#"{{"path":"Design","depth":2,"after":"{after}"}}"#);
    let second = b.run_cap("list_dir", &json, Some(1024));
    let mut all = names(&text);
    all.extend(names(second.ok()));
    let want: Vec<String> = (0..40).map(|n| format!("f{n:02}.svg")).collect();
    assert_eq!(all, want, "{text}\n{}", second.text);
}

// T-FIL-06-4
#[test]
fn big_nested_folder_is_cut_at_fifty() {
    let b = bench();
    for n in 0..80 {
        b.fs.put("f1", &format!("many/m{n:02}.txt"), "x");
    }
    let got = b.run_cap("list_dir", r#"{"path":"Design","depth":2}"#, Some(16_384));
    let text = got.ok();
    let rows: Vec<&str> = text.lines().collect();
    let at = rows.iter().position(|r| *r == "many/").expect("many/");
    let under: Vec<&&str> = rows[at + 1..]
        .iter()
        .take_while(|r| r.starts_with("  m"))
        .collect();
    assert_eq!(under.len(), 50, "{text}");
    assert_eq!(rows.get(at + 51), Some(&"  (30 more)"), "{text}");
}

// T-FIL-07-1
#[test]
fn missing_file_lists_close_names() {
    let b = bench();
    for name in ["notes.md", "note.txt", "notes-old.md", "zebra.md"] {
        b.fs.put("f1", name, "x");
    }
    let got = b.run("read_file", r#"{"path":"Design/note.md"}"#);
    assert_eq!(got.code(), "files.not_found");
    assert_eq!(
        got.text,
        "Nothing is at Design/note.md. Close names: Design/notes.md, Design/note.txt."
    );
}

// T-FIL-07-2
#[test]
fn missing_folder_on_the_way_is_named() {
    let b = bench();
    b.fs.mkdir("f1", "doc");
    b.fs.mkdir("f1", "pictures");
    let got = b.run("read_file", r#"{"path":"Design/docs/a.md"}"#);
    assert_eq!(got.code(), "files.not_found");
    assert_eq!(
        got.text,
        "Design/docs is not there. Close names: Design/doc/."
    );
}

// T-FIL-07-3
#[test]
fn change_tools_give_no_names() {
    let b = bench();
    b.fs.put("f1", "notes.md", "x");
    let got = b.run("trash_path", r#"{"path":"Design/note.md"}"#);
    assert_eq!(got.code(), "files.not_found");
    assert_eq!(got.text, "Nothing is at Design/note.md.");
}
