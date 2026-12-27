// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `search_files` by wildcard and pattern, and how a hit's line is
//! numbered.

mod files_common;

use files_common::*;
use harness_toolkit::files::lines::matching_lines;
use std::collections::BTreeSet;

// T-FIL-03-2
#[test]
fn hit_is_numbered_on_the_piece_it_starts_on() {
    let content = format!("{}needle{}\n", "c".repeat(509), "d".repeat(40));
    let hits = matching_lines(&content, "needle");
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].0, 1);
    assert!(hits[0].1.ends_with("nee"), "{:?}", hits[0].1);
}

// T-FIL-08-1
#[test]
fn wildcard_without_slash_matches_base_names_at_any_depth() {
    let b = bench();
    b.fs.put_at("f1", "a.md", "a", 1000);
    b.fs.put_at("f1", "sub/b.md", "b", 3000);
    b.fs.put_at("f1", "sub/c.txt", "c", 2000);
    let got = b.run("search_files", r#"{"path":"Design","query":"*.md"}"#);
    assert_eq!(got.ok(), "Design/sub/b.md\nDesign/a.md\n");
}

// T-FIL-08-2
#[test]
fn unclosed_class_is_a_bad_pattern() {
    let b = bench();
    let got = b.run("search_files", r#"{"path":"Design","query":"a[bc"}"#);
    assert_eq!(got.code(), "files.bad_pattern");
    assert_eq!(
        got.text,
        "The pattern does not compile: unclosed [ at character 2."
    );
}

// T-FIL-08-4
#[test]
fn names_search_continues_by_count() {
    let b = bench();
    for n in 0..100 {
        b.fs.put("f1", &format!("n{n:03}.md"), "x");
    }
    let query = r#"{"path":"Design","query":"*.md"}"#;
    let first = b.run_cap("search_files", query, Some(1024));
    let text = first.ok().to_owned();
    let last = text.lines().last().unwrap_or("");
    let after: String = last
        .split("after = ")
        .nth(1)
        .expect("a closing line")
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let json = format!(r#"{{"path":"Design","query":"*.md","after":{after}}}"#);
    let second = b.run_cap("search_files", &json, Some(1024));
    let rows: Vec<&str> = text
        .lines()
        .chain(second.ok().lines())
        .filter(|l| l.starts_with("Design/"))
        .collect();
    let unique: BTreeSet<&&str> = rows.iter().collect();
    assert_eq!(unique.len(), rows.len(), "a path appears twice");
    let ends_more = second
        .text
        .lines()
        .last()
        .is_some_and(|l| l.contains(" more"));
    assert!(rows.len() == 100 || ends_more, "{}", second.text);
}

// T-FIL-09-1
#[test]
fn regex_search_lists_hits_in_path_then_line_order() {
    let b = bench();
    b.fs.put("f1", "a.rs", "fn  one() {}\nlet x = 1;\nfn two() {}\n");
    b.fs.put("f1", "b.rs", "fn three() {}\n");
    let got = b.run(
        "search_files",
        r#"{"path":"Design","query":"fn\\s+\\w+","in":"regex"}"#,
    );
    // Three hits or fewer show their context (rule 11), so the hit rows
    // are compared.
    let hits: Vec<&str> = got.ok().lines().filter(|l| l.contains(".rs:")).collect();
    assert_eq!(
        hits,
        vec![
            "Design/a.rs:1: fn  one() {}",
            "Design/a.rs:3: fn two() {}",
            "Design/b.rs:1: fn three() {}"
        ]
    );
}

// T-FIL-09-2
#[test]
fn bad_regex_gives_the_position() {
    let b = bench();
    let got = b.run(
        "search_files",
        r#"{"path":"Design","query":"(","in":"regex"}"#,
    );
    assert_eq!(got.code(), "files.bad_pattern");
    assert_eq!(
        got.text,
        "The pattern does not compile: unclosed group at character 1."
    );
}

// T-FIL-09-3
#[test]
fn wildcard_tail_limits_the_files_searched() {
    let b = bench();
    b.fs.put("f1", "a.md", "alpha\n");
    b.fs.put("f1", "a.txt", "alpha\n");
    let got = b.run(
        "search_files",
        r#"{"path":"Design/*.md","query":"alpha","in":"text"}"#,
    );
    assert_eq!(got.ok(), "Design/a.md:1: alpha\n");
}
