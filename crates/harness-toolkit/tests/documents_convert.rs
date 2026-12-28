// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `doc_convert`: the family table, the sheet of a workbook, a name that
//! never replaces a file, and the refusals before the converter runs.

mod files_common;

use files_common::*;
use harness_core::clock::FixedClock;
use harness_core::kits::{documents_errors, files_errors};
use harness_toolkit::documents::{next_free_name, DocumentsKit, FakeDocuments};
use std::sync::Arc;

/// Design (`f1`) and Budget (`f3`) linked; the documents kit over the
/// memory store with a fake converter.
fn converting() -> (Bench, Arc<FakeDocuments>) {
    let mut b = bench();
    b.fs.link("chat", "f3", "Budget", false);
    let fake = Arc::new(FakeDocuments::new(b.fs.clone()));
    let kit = DocumentsKit::new(
        b.fs.clone(),
        Some(fake.clone()),
        None,
        Arc::new(FixedClock(0)),
    );
    b.tools = kit.tools();
    (b, fake)
}

fn convert(b: &Bench, json: &str) -> Done {
    b.run("doc_convert", json)
}

// T-KIT-08-1
#[test]
fn one_sheet_needs_no_name() {
    let (b, fake) = converting();
    b.fs.put_hollow("f3", "plan.xlsx", 4096);
    fake.workbook("Budget/plan.xlsx", &["Q1"]);
    let done = convert(&b, r#"{"path":"Budget/plan.xlsx","to":"csv"}"#);
    assert!(
        done.ok().starts_with("Wrote Budget/plan.csv"),
        "{}",
        done.text
    );
    assert_eq!(fake.asked(), [Some("Q1".to_owned())]);
}

// T-KIT-08-2
#[test]
fn several_sheets_need_a_name() {
    let (b, fake) = converting();
    b.fs.put_hollow("f3", "plan.xlsx", 4096);
    fake.workbook("Budget/plan.xlsx", &["Q1", "Q2"]);
    let done = convert(&b, r#"{"path":"Budget/plan.xlsx","to":"csv"}"#);
    assert_eq!(done.code(), documents_errors::SHEET_NEEDED);
    assert_eq!(done.text, "plan.xlsx has 2 sheets; name one: Q1, Q2");
    assert!(b.fs.size("f3", "plan.csv").is_none());
    assert!(fake.asked().is_empty());
}

// T-KIT-08-3
#[test]
fn unknown_sheet_lists_the_names() {
    let (b, fake) = converting();
    b.fs.put_hollow("f3", "plan.xlsx", 4096);
    fake.workbook("Budget/plan.xlsx", &["Q1", "Q2"]);
    let done = convert(&b, r#"{"path":"Budget/plan.xlsx","to":"csv","sheet":"Q9"}"#);
    assert_eq!(done.code(), documents_errors::NO_SHEET);
    assert_eq!(done.text, "sheets: Q1, Q2");
}

// T-KIT-11-2
#[test]
fn target_name_never_replaces_a_file() {
    let existing = [
        "Design/report.pdf".to_owned(),
        "Design/report 2.pdf".to_owned(),
    ];
    let name = next_free_name("Design/report.md", "pdf", &existing);
    assert_eq!(name.as_deref(), Some("Design/report 3.pdf"));
    let upper = ["REPORT.PDF".to_owned()];
    assert_eq!(
        next_free_name("report.md", "pdf", &upper).as_deref(),
        Some("report 2.pdf")
    );
    let all: Vec<String> = std::iter::once("a.pdf".to_owned())
        .chain((2..=99).map(|n| format!("a {n}.pdf")))
        .collect();
    assert_eq!(next_free_name("a.md", "pdf", &all), None);
}

// T-KIT-11-3
#[test]
fn convert_writes_beside_the_source() {
    let (b, fake) = converting();
    b.fs.put("f1", "notes.md", "# Notes\n");
    fake.output(2048, Some(3), &[]);
    let done = convert(&b, r#"{"path":"Design/notes.md","to":"pdf"}"#);
    assert_eq!(done.ok(), "Wrote Design/notes.pdf (2 KB, 3 pages)");
    assert_eq!(b.fs.size("f1", "notes.pdf"), Some(2048));
    assert!(done.meta("created").is_some());
}

#[test]
fn a_taken_name_gets_the_next_number_and_fonts_are_named() {
    let (b, fake) = converting();
    b.fs.put("f1", "notes.md", "# Notes\n");
    b.fs.put("f1", "notes.pdf", "old");
    fake.output(4096, None, &["Garamond", "Futura"]);
    let done = convert(&b, r#"{"path":"Design/notes.md","to":"pdf"}"#);
    let want = "Wrote Design/notes 2.pdf (4 KB)\nfonts replaced: Garamond, Futura";
    assert_eq!(done.ok(), want);
    assert_eq!(b.fs.get("f1", "notes.pdf").as_deref(), Some("old"));
}

#[test]
fn refusals_come_before_the_converter() {
    let (b, fake) = converting();
    b.fs.put("f1", "notes.md", "# Notes\n");
    b.fs.put_hollow("f1", "scan.pdf", 10);
    b.fs.put_hollow("f1", "big.docx", 61 << 20);
    let cases = [
        (
            r#"{"path":"Design/notes.md","to":"xlsx"}"#,
            documents_errors::BAD_PAIR,
            "a md file converts to pdf, docx, odt; not xlsx",
        ),
        (
            r#"{"path":"Design/scan.pdf","to":"docx"}"#,
            documents_errors::BAD_PAIR,
            "a pdf cannot be converted",
        ),
        (
            r#"{"path":"Design/big.docx","to":"pdf"}"#,
            documents_errors::TOO_LARGE,
            "Design/big.docx is 61 MB; the limit is 50 MB",
        ),
        (
            r#"{"path":"Design/notes.md","to":"pdf","sheet":"Q1"}"#,
            documents_errors::BAD_INPUT,
            "sheet is only for csv",
        ),
    ];
    for (json, code, text) in cases {
        let done = convert(&b, json);
        assert_eq!((done.code(), done.text.as_str()), (code, text), "{json}");
    }
    assert!(fake.asked().is_empty());
    fake.unavailable();
    let done = convert(&b, r#"{"path":"Design/notes.md","to":"pdf"}"#);
    assert_eq!(done.code(), documents_errors::NO_WORKER);
}

#[test]
fn a_failed_conversion_names_the_source() {
    let (b, fake) = converting();
    b.fs.put("f1", "notes.md", "# Notes\n");
    fake.broken("Design/notes.md");
    let done = convert(&b, r#"{"path":"Design/notes.md","to":"pdf"}"#);
    assert_eq!(done.code(), documents_errors::FAILED);
    assert_eq!(
        done.text,
        "Design/notes.md could not be converted: the file is damaged"
    );
}

#[test]
fn the_approval_names_the_new_file() {
    let (b, _) = converting();
    b.fs.put("f1", "notes.md", "# Notes\n");
    let done = convert(&b, r#"{"path":"Design/notes.md","to":"pdf"}"#);
    let access = done.access.expect("an access");
    let lines: Vec<String> = access
        .preview
        .iter()
        .map(|p| format!("{}: {}", p.label, p.value))
        .collect();
    assert_eq!(
        lines,
        ["From: Design/notes.md", "New file: Design/notes.pdf"]
    );
}

// As `write_file` and `save_url`: a folder linked for reading only, or a
// new file at a protected place, is refused before any approval.
#[test]
fn a_target_no_tool_writes_is_refused_before_asking() {
    let (b, fake) = converting();
    b.fs.put("f2", "notes.md", "# Notes");
    let done = convert(&b, r#"{"path":"Notes/notes.md","to":"pdf"}"#);
    assert_eq!(done.code(), files_errors::READ_ONLY);
    assert_eq!(done.text, "Notes is linked for reading only.");
    assert!(done.access.is_none());
    b.fs.put_hollow("f1", "agents.docx", 100);
    let done = convert(&b, r#"{"path":"Design/agents.docx","to":"md"}"#);
    assert_eq!(done.code(), files_errors::PROTECTED);
    assert!(done.access.is_none());
    assert!(fake.asked().is_empty());
    assert!(b.fs.size("f1", "agents.md").is_none());
}
