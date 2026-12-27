// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `edit_file`: the ladder, `all`, re-indenting, and what is refused.

mod files_common;

use files_common::*;
use harness_core::kits::FILES_SPECS;
use harness_toolkit::files::contract::v2::{Meddle, Moment};

fn edit(b: &Bench, path: &str, find: &str, replace: &str) -> Done {
    let input = harness_core::Value::object([
        ("path", harness_core::Value::from(path)),
        ("find", harness_core::Value::from(find)),
        ("replace", harness_core::Value::from(replace)),
    ]);
    b.run_input("edit_file", &input, None)
}

// T-FIL-03-3
#[test]
fn edit_inside_a_long_line_matches_real_text() {
    let b = bench();
    let content = format!("{}foo(bar){}", "x".repeat(510), "y".repeat(100));
    b.fs.put("f1", "min.js", &content);
    let got = edit(&b, "Design/min.js", "foo(bar)", "foo(baz)");
    let text = got.ok();
    assert!(
        text.starts_with("Edited Design/min.js, matched by the exact text. Lines 1 to 2 now read:"),
        "{text}"
    );
    let now = b.fs.get("f1", "min.js").unwrap();
    assert_eq!(&now[510..518], "foo(baz)");
}

// T-FIL-04-3
#[test]
fn mark_is_hidden_on_read_and_kept_on_edit() {
    let b = bench();
    b.fs.put_bytes("f1", "m.txt", &[0xEF, 0xBB, 0xBF, b'a', b'\n', b'b', b'\n']);
    let read = b.run("read_file", r#"{"path":"Design/m.txt"}"#);
    assert_eq!(read.ok(), "Design/m.txt, lines 1 to 2 of 2.\na\nb\n");
    edit(&b, "Design/m.txt", "a", "c").ok();
    assert_eq!(
        b.fs.bytes("f1", "m.txt").unwrap(),
        vec![0xEF, 0xBB, 0xBF, b'c', b'\n', b'b', b'\n']
    );
}

// T-FIL-14-3
#[test]
fn edit_retries_once_when_the_file_changes_under_it() {
    let b = bench();
    b.fs.put("f1", "a.md", "a\nb\n");
    // Another writer adds a line between the edit's read and its write.
    let put = Meddle::Put {
        folder: "f1",
        path: "a.md",
        text: "a\nb\nc\n",
    };
    b.fs.meddle(Moment::Checked, put);
    edit(&b, "Design/a.md", "a", "A").ok();
    assert_eq!(b.fs.get("f1", "a.md").as_deref(), Some("A\nb\nc\n"));
}

// T-FIL-15-1
#[test]
fn all_replaces_every_exact_match() {
    let b = bench();
    b.fs.put("f1", "a.txt", "x=1\ny=1\nx=1\n");
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/a.txt","find":"x=1","replace":"x=2","all":true}"#,
    );
    assert_eq!(
        got.ok(),
        "Edited Design/a.txt: 2 places replaced, the first on line 1."
    );
    assert_eq!(b.fs.get("f1", "a.txt").as_deref(), Some("x=2\ny=1\nx=2\n"));
}

#[test]
fn all_keeps_the_files_line_endings() {
    let b = bench();
    b.fs.put("f1", "a.txt", "x=1\r\ny=1\r\nx=1\r\n");
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/a.txt","find":"x=1","replace":"x=2\nz=3","all":true}"#,
    );
    got.ok();
    let now = b.fs.get("f1", "a.txt");
    assert_eq!(now.as_deref(), Some("x=2\r\nz=3\r\ny=1\r\nx=2\r\nz=3\r\n"));
}

// T-FIL-15-2
#[test]
fn all_never_uses_a_tolerant_step() {
    let b = bench();
    b.fs.put("f1", "a.txt", "a  \nb\na  \n");
    let got = b.run(
        "edit_file",
        r#"{"path":"Design/a.txt","find":"a\n","replace":"c\n","all":true}"#,
    );
    assert_eq!(got.code(), "files.no_match");
    assert!(
        got.text.contains("all needs the exact text."),
        "{}",
        got.text
    );
    assert_eq!(b.fs.get("f1", "a.txt").as_deref(), Some("a  \nb\na  \n"));
}

// T-FIL-15-4
#[test]
fn empty_find_is_an_input_error() {
    let b = bench();
    b.fs.put("f1", "a.txt", "a\n");
    let got = edit(&b, "Design/a.txt", "", "b");
    assert_eq!(got.code(), "tool.input");
    assert_eq!(
        got.text,
        "find is empty; give the text to replace, or use write_file."
    );
}

// T-FIL-16-1
#[test]
fn replacement_takes_the_files_indentation() {
    let b = bench();
    b.fs.put("f1", "a.py", "def f():\n        return 1\n");
    let got = edit(&b, "Design/a.py", "    return 1", "    x = 2\n    return x");
    let text = got.ok();
    assert!(text.contains("matched by the exact text"), "{text}");
    let first = text.lines().next().unwrap();
    assert!(
        first.ends_with("Indentation was adjusted to the file."),
        "{first}"
    );
    assert_eq!(
        b.fs.get("f1", "a.py").as_deref(),
        Some("def f():\n        x = 2\n        return x\n")
    );
}

// T-FIL-16-2
#[test]
fn tab_indentation_is_kept() {
    let b = bench();
    b.fs.put("f1", "a.go", "\tfoo()\n");
    edit(&b, "Design/a.go", "  foo()", "  bar()\n  baz()").ok();
    assert_eq!(
        b.fs.get("f1", "a.go").as_deref(),
        Some("\tbar()\n\tbaz()\n")
    );
}

// T-FIL-16-3
#[test]
fn exact_match_is_not_reindented() {
    let b = bench();
    b.fs.put("f1", "a.py", "    return 1\n");
    let got = edit(&b, "Design/a.py", "    return 1", "return 2");
    assert!(!got.ok().contains("Indentation"), "{}", got.text);
    assert_eq!(b.fs.get("f1", "a.py").as_deref(), Some("return 2\n"));
}

// T-FIL-34-1
#[test]
fn an_edits_list_is_refused() {
    let b = bench();
    b.fs.put("f1", "a.md", "one\n");
    let got = b.run("edit_file", r#"{"path":"Design/a.md","edits":"x"}"#);
    assert_eq!(got.code(), "tool.input");
    assert!(got.text.contains("edits"), "{}", got.text);
    assert_eq!(b.fs.get("f1", "a.md").as_deref(), Some("one\n"));
}

// T-FIL-35-1
#[test]
fn a_one_letter_difference_never_matches() {
    let b = bench();
    b.fs.put("f1", "a.md", "the quick brown fox\n");
    let got = edit(&b, "Design/a.md", "the quick brawn fox", "x");
    assert_eq!(got.code(), "files.no_match");
    assert_eq!(
        b.fs.get("f1", "a.md").as_deref(),
        Some("the quick brown fox\n")
    );
}

// T-FIL-37-1
#[test]
fn no_files_tool_has_a_command_field() {
    for spec in FILES_SPECS {
        let tool = harness_core::kits::kit_spec(spec.name)
            .expect("a kit spec")
            .tool_spec();
        let fields = tool.input_schema.get("properties").expect("fields");
        for word in ["command", "mode", "action"] {
            assert!(fields.get(word).is_none(), "{} has {word}", spec.name);
        }
    }
}
