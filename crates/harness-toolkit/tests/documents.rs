// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `present_files` and `artifact_write`: what is presented and how, what
//! refuses a call whole, and an artifact's versions.

mod files_common;

use files_common::*;
use harness_core::clock::FixedClock;
use harness_core::kits::{documents_errors, files_errors};
use harness_core::Value;
use harness_toolkit::documents::{split_paths, DocumentsKit};
use harness_toolkit::services::FakeArtifacts;
use std::sync::Arc;

/// The files bench with the documents kit's tools.
fn documents(artifacts: Option<Arc<FakeArtifacts>>) -> Bench {
    let mut b = bench();
    let store = artifacts.map(|a| a as Arc<dyn harness_toolkit::services::ArtifactStore>);
    let kit = DocumentsKit::new(b.fs.clone(), None, store, Arc::new(FixedClock(0)));
    b.tools = kit.tools();
    b
}

fn present(b: &Bench, paths: &[&str], note: Option<&str>) -> Done {
    let mut fields = vec![("paths", Value::from(paths.join("\n").as_str()))];
    if let Some(n) = note {
        fields.push(("note", Value::from(n)));
    }
    b.run_input("present_files", &Value::object(fields), None)
}

// T-KIT-09-1
#[test]
fn present_takes_one_to_eight_paths() {
    let lines = |n: usize| {
        (0..n)
            .map(|i| format!("Design/{i}.md\n"))
            .collect::<String>()
    };
    assert_eq!(split_paths(&lines(8)).unwrap().len(), 8);
    for n in [0, 9] {
        let e = split_paths(&lines(n)).unwrap_err();
        assert_eq!(e.code, documents_errors::TOO_MANY);
        assert_eq!(e.message, format!("give 1 to 8 paths; got {n}"));
    }
    let blank_and_repeat = "Design/a.md\n\n  Design/a.md \nDesign/b.md";
    assert_eq!(
        split_paths(blank_and_repeat).unwrap(),
        ["Design/a.md", "Design/b.md"]
    );
}

// T-KIT-09-2
#[test]
fn present_lists_files_and_writes_meta() {
    let b = documents(None);
    b.fs.put_hollow("f1", "report.pdf", 48_213);
    let done = present(&b, &["Design/report.pdf"], Some("Final report"));
    assert_eq!(done.ok(), "Presented Design/report.pdf (47 KB)");
    let want = r#"[{"bytes":48213,"media_type":"application/pdf","path":"Design/report.pdf"}]"#;
    assert_eq!(done.meta("presented").unwrap().to_json(), want);
    assert_eq!(
        done.meta("note").and_then(|v| v.as_str()),
        Some("Final report")
    );
}

// T-KIT-09-3
#[test]
fn one_bad_path_presents_nothing() {
    let b = documents(None);
    b.fs.put("f1", "a.md", "# A");
    b.fs.mkdir("f1", "img");
    let done = present(&b, &["Design/a.md", "Design/img"], None);
    assert_eq!(done.code(), documents_errors::NOT_FILE);
    assert_eq!(done.text, "Design/img is a folder; nothing was presented");
    assert!(done.meta("presented").is_none());
}

// T-AGT-21-1, as present_files is specified by the documents kit.
#[test]
fn present_two_existing_files() {
    let b = documents(None);
    b.fs.put_hollow("f1", "report.md", 1200);
    b.fs.put_hollow("f1", "data.csv", 300);
    let done = present(
        &b,
        &["Design/report.md", "Design/data.csv"],
        Some("Final report and its data"),
    );
    let want = "Presented 2 files:\nDesign/report.md (1 KB)\nDesign/data.csv (300 bytes)";
    assert_eq!(done.ok(), want);
    let cards = done.meta("presented").unwrap().to_json();
    let want = r#"[{"bytes":1200,"media_type":"text/markdown","path":"Design/report.md"},{"bytes":300,"media_type":"text/csv","path":"Design/data.csv"}]"#;
    assert_eq!(cards, want);
}

// T-AGT-21-2, with the documents kit's codes.
#[test]
fn one_missing_path_presents_nothing() {
    let b = documents(None);
    b.fs.put("f1", "report.md", "# R");
    let done = present(&b, &["Design/report.md", "Design/missing.md"], None);
    assert_eq!(done.code(), files_errors::NOT_FOUND);
    assert!(done.text.contains("Design/missing.md"), "{}", done.text);
    assert!(done.text.ends_with("; nothing was presented"));
    assert!(done.meta.is_none());
}

// T-AGT-21-3, with the documents kit's limit of 8 a call.
#[test]
fn nine_paths_are_refused_before_any_lookup() {
    let b = documents(None);
    let paths: Vec<String> = (0..9).map(|i| format!("Design/{i}.md")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let done = present(&b, &paths, None);
    assert_eq!(done.code(), documents_errors::TOO_MANY);
    assert_eq!(done.text, "give 1 to 8 paths; got 9");
    assert!(b.fs.opened().is_empty());
}

#[test]
fn a_turn_presents_at_most_sixteen_files() {
    let b = documents(None);
    let names: Vec<String> = (0..8).map(|i| format!("{i}.md")).collect();
    for n in &names {
        b.fs.put("f1", n, "x");
    }
    let paths: Vec<String> = names.iter().map(|n| format!("Design/{n}")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    present(&b, &paths, None).ok();
    present(&b, &paths, None).ok();
    let done = present(&b, &paths[..1], None);
    assert_eq!(done.code(), documents_errors::TOO_MANY);
    assert_eq!(done.text, "this turn already presented 16 files");
}

#[test]
fn a_long_note_is_refused_and_lines_are_joined() {
    let b = documents(None);
    b.fs.put("f1", "a.md", "x");
    let long = "n".repeat(231);
    let done = present(&b, &["Design/a.md"], Some(&long));
    assert_eq!(done.code(), documents_errors::BAD_INPUT);
    assert_eq!(done.text, "note is 231 characters; the limit is 200");
    let done = present(&b, &["Design/a.md"], Some(" one\ntwo "));
    assert_eq!(done.meta("note").and_then(|v| v.as_str()), Some("one two"));
}

fn write(b: &Bench, json: &str) -> Done {
    b.run("artifact_write", json)
}

#[test]
fn artifact_write_is_left_out_without_a_store() {
    let names = |b: &Bench| b.tools.iter().map(|t| t.spec().name).collect::<Vec<_>>();
    assert_eq!(names(&documents(None)), ["present_files", "doc_convert"]);
    let b = documents(Some(Arc::default()));
    assert_eq!(
        names(&b),
        ["present_files", "artifact_write", "doc_convert"]
    );
}

// T-KIT-10-2 (the events are checked on the host, which logs them)
#[test]
fn second_write_makes_version_two() {
    let b = documents(Some(Arc::default()));
    let one = write(&b, r##"{"title":"Plan","kind":"markdown","text":"# A"}"##);
    assert_eq!(one.ok(), "Saved art_0001 version 1 (3 bytes)");
    let two = write(
        &b,
        r##"{"title":"Plan","kind":"markdown","text":"# B","artifact":"art_0001"}"##,
    );
    assert_eq!(two.ok(), "Saved art_0001 version 2 (3 bytes)");
}

// T-KIT-10-3
#[test]
fn kind_cannot_change_between_versions() {
    let b = documents(Some(Arc::default()));
    write(&b, r##"{"title":"Plan","kind":"markdown","text":"# A"}"##).ok();
    let done = write(
        &b,
        r#"{"title":"Plan","kind":"csv","text":"a,b","artifact":"art_0001"}"#,
    );
    assert_eq!(done.code(), documents_errors::KIND_CHANGED);
    assert_eq!(
        done.text,
        "art_0001 is markdown; a version cannot change kind"
    );
}

#[test]
fn artifact_checks_come_before_the_store() {
    let store = Arc::new(FakeArtifacts::default());
    let b = documents(Some(store.clone()));
    let cases = [
        (
            r#"{"title":"P","kind":"pdf","text":"x"}"#,
            documents_errors::BAD_KIND,
        ),
        (
            r#"{"title":" ","kind":"text","text":"x"}"#,
            documents_errors::BAD_INPUT,
        ),
        (
            r#"{"title":"P","kind":"text","text":"x","artifact":"art_0009"}"#,
            documents_errors::BAD_INPUT,
        ),
    ];
    for (json, code) in cases {
        assert_eq!(write(&b, json).code(), code, "{json}");
    }
    let big = format!(
        r#"{{"title":"P","kind":"text","text":"{}"}}"#,
        "x".repeat(300 << 10)
    );
    let done = write(&b, &big);
    assert_eq!(done.code(), documents_errors::TOO_LARGE);
    assert_eq!(done.text, "text is 300 KB; the limit is 256 KB");
    store.fail(true);
    let done = write(&b, r#"{"title":"P","kind":"text","text":"x"}"#);
    assert_eq!(done.code(), documents_errors::NO_STORE);
}
