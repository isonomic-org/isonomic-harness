// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `write_file`: endings, appends, the read guard, the diff in the meta
//! and the JSON warning.

mod files_common;

use files_common::*;
use harness_core::*;

/// Read the whole file first, as the guard needs.
fn read(b: &Bench, path: &str) {
    b.run("read_file", &format!(r#"{{"path":"{path}"}}"#)).ok();
}

// T-FIL-13-1
#[test]
fn replace_keeps_the_files_crlf_style() {
    let b = bench();
    b.fs.put("f1", "a.txt", "one\r\ntwo\r\n");
    read(&b, "Design/a.txt");
    let got = b.run(
        "write_file",
        r#"{"path":"Design/a.txt","text":"uno\ndos\n"}"#,
    );
    assert_eq!(got.ok(), "Replaced Design/a.txt (10 bytes, was 10).");
    assert_eq!(b.fs.get("f1", "a.txt").as_deref(), Some("uno\r\ndos\r\n"));
}

// T-FIL-13-2
#[test]
fn append_reports_the_new_size() {
    let b = bench();
    b.fs.put("f1", "log.txt", "a\n");
    let got = b.run(
        "write_file",
        r#"{"path":"Design/log.txt","text":"b\n","append":true}"#,
    );
    assert_eq!(
        got.ok(),
        "Appended 2 bytes to Design/log.txt (now 4 bytes)."
    );
    assert_eq!(b.fs.get("f1", "log.txt").as_deref(), Some("a\nb\n"));
}

// T-FIL-13-3
#[test]
fn container_document_is_not_written_as_text() {
    let b = bench();
    let got = b.run("write_file", r#"{"path":"Design/r.docx","text":"hello"}"#);
    assert_eq!(got.code(), "files.not_text");
    assert_eq!(
        got.text,
        "Design/r.docx is a document; these tools write text only."
    );
    assert_eq!(b.fs.get("f1", "r.docx"), None);
}

// T-FIL-14-1
#[test]
fn replace_of_an_unread_file_is_refused() {
    let b = bench();
    b.fs.put("f1", "a.md", "old\n");
    let got = b.run("write_file", r#"{"path":"Design/a.md","text":"new\n"}"#);
    assert_eq!(got.code(), "files.not_read");
    assert_eq!(
        got.text,
        "Design/a.md exists and this session has not read all of it. Read it, or use edit_file."
    );
    assert_eq!(b.fs.get("f1", "a.md").as_deref(), Some("old\n"));
}

// T-FIL-21-1
#[test]
fn edit_meta_carries_one_hunk_with_three_context_lines() {
    let b = bench();
    let lines: String = (1..=10).map(|n| format!("{n}\n")).collect();
    b.fs.put("f1", "a.txt", &lines);
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/a.txt","find":"5","replace":"five"}"#,
    );
    got.ok();
    assert_eq!(got.meta("added"), Some(&Value::from(1u64)));
    assert_eq!(got.meta("removed"), Some(&Value::from(1u64)));
    let hunk = Value::object([
        ("old_start", Value::from(2u64)),
        ("old_lines", Value::from(7u64)),
        ("new_start", Value::from(2u64)),
        ("new_lines", Value::from(7u64)),
        ("text", Value::from(" 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n")),
    ]);
    assert_eq!(got.meta("diff"), Some(&Value::Array(vec![hunk])));
}

// T-FIL-21-2
#[test]
fn a_large_change_keeps_only_the_counts() {
    let b = bench();
    b.fs.put("f1", "a.txt", &"a\n".repeat(300));
    read(&b, "Design/a.txt");
    let text = "b\\n".repeat(300);
    let json = format!(r#"{{"path":"Design/a.txt","text":"{text}"}}"#);
    let got = b.run("write_file", &json);
    got.ok();
    assert_eq!(got.meta("added"), Some(&Value::from(300u64)));
    assert_eq!(got.meta("removed"), Some(&Value::from(300u64)));
    assert_eq!(got.meta("diff"), None);
}

// T-FIL-22-1
#[test]
fn an_edit_that_breaks_json_warns_with_the_position() {
    let b = bench();
    b.fs.put("f1", "c.json", "{\"a\": 1}\n");
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/c.json","find":"1}","replace":"1,}"}"#,
    );
    let last = got.ok().lines().last().unwrap_or("").to_owned();
    assert_eq!(
        last,
        "Warning: Design/c.json is not valid JSON at line 1, column 9."
    );
    assert_eq!(b.fs.get("f1", "c.json").as_deref(), Some("{\"a\": 1,}\n"));
}

// T-FIL-22-2
#[test]
fn an_already_broken_file_gives_no_warning() {
    let b = bench();
    b.fs.put("f1", "c.json", "{\"a\": 1,,}\n");
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/c.json","find":"\"a\"","replace":"\"b\""}"#,
    );
    assert!(
        !got.ok().lines().any(|l| l.starts_with("Warning:")),
        "{}",
        got.text
    );
}

// T-FIL-22-3
#[test]
fn an_append_is_not_checked() {
    let b = bench();
    b.fs.put("f1", "c.json", "{\"a\": [1,\n");
    let got = b.run(
        "write_file",
        r#"{"path":"Design/c.json","text":"2,\n","append":true}"#,
    );
    assert_eq!(
        got.ok(),
        "Appended 3 bytes to Design/c.json (now 13 bytes)."
    );
}

// Asked by package 08: extra names a session's change tools leave alone.
#[test]
fn a_name_the_session_protects_is_not_changed() {
    let b = bench();
    b.fs.put("f1", "SKILL.md", "one\n");
    read(&b, "Design/SKILL.md");
    let session = SessionId::from(b.session.as_str());
    b.kit.protect(&session, &["skill.md".to_string()]);
    let got = b.run("write_file", r#"{"path":"Design/SKILL.md","text":"two\n"}"#);
    assert_eq!(got.code(), "files.protected");
    assert_eq!(got.text, "Design/SKILL.md is not changed by these tools.");
    assert_eq!(b.fs.get("f1", "SKILL.md").as_deref(), Some("one\n"));
    b.kit.forget_sessions(&[session]);
    read(&b, "Design/SKILL.md");
    let got = b.run("write_file", r#"{"path":"Design/SKILL.md","text":"two\n"}"#);
    assert_eq!(got.ok(), "Replaced Design/SKILL.md (4 bytes, was 4).");
}
