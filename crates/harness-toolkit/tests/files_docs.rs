// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Documents and notebooks read as text.

mod files_common;

use files_common::*;
use harness_toolkit::files::{DocText, FakeReader, FilesKit, MemoryFs};
use std::sync::Arc;

/// Design linked, with a reader of `kinds`.
fn with_reader(kinds: &[&str]) -> (Bench, Arc<FakeReader>) {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    let reader = Arc::new(FakeReader::new(kinds));
    let kit = FilesKit::with_reader(fs.clone(), reader.clone());
    (with_kit(fs, kit), reader)
}

// T-FIL-24-2
#[test]
fn no_reader_gives_its_code() {
    let (b, _) = with_reader(&[]);
    b.fs.put_bytes("f1", "s.pptx", b"PK\x03\x04");
    let got = b.run("read_file", r#"{"path":"Design/s.pptx"}"#);
    assert_eq!(got.code(), "files.no_reader");
    assert_eq!(got.text, "No reader for .pptx on this device.");
}

// T-FIL-24-3
#[test]
fn second_page_uses_the_cached_text() {
    let (b, reader) = with_reader(&["pdf"]);
    b.fs.put_bytes("f1", "r.pdf", b"%PDF-1.7");
    let text: String = (1..=500).map(|n| format!("line {n}\n")).collect();
    let doc = DocText {
        text,
        kind: "PDF".into(),
        units: 9,
        blank: Vec::new(),
        cut: false,
    };
    reader.script("f1", "r.pdf", Ok(doc));
    let first = b.run_cap("read_file", r#"{"path":"Design/r.pdf"}"#, Some(1024));
    let head = first.ok().lines().next().unwrap().to_owned();
    let next: usize = head
        .split("from_line = ")
        .nth(1)
        .expect("a next line")
        .trim_end_matches('.')
        .parse()
        .unwrap();
    let json = format!(r#"{{"path":"Design/r.pdf","from_line":{next}}}"#);
    let second = b.run_cap("read_file", &json, Some(1024));
    let body = second.ok().split_once('\n').unwrap().1;
    assert!(body.starts_with(&format!("line {next}\n")), "{body}");
    assert_eq!(reader.calls(), 1);
}

fn notebook(b: &Bench, json: &str) -> Done {
    b.fs.put("f1", "n.ipynb", json);
    b.run("read_file", r#"{"path":"Design/n.ipynb"}"#)
}

// T-FIL-25-1
#[test]
fn notebook_cells_are_rendered_in_order() {
    let b = bench();
    let json = r##"{"cells":[{"cell_type":"markdown","source":"# Title"},{"cell_type":"code","source":["print(1)"],"outputs":[{"output_type":"stream","text":"1\n"}]}]}"##;
    assert_eq!(
        notebook(&b, json).ok(),
        "Design/n.ipynb (notebook, 2 cells, as text), lines 1 to 6 of 6.\n== Cell 1 (markdown) ==\n# Title\n== Cell 2 (code) ==\nprint(1)\n-- Output --\n1\n"
    );
}

// T-FIL-25-2
#[test]
fn an_image_output_is_named_not_inlined() {
    let b = bench();
    let png = "A".repeat(16_384);
    let json = format!(
        r#"{{"cells":[{{"cell_type":"code","source":"plot()","outputs":[{{"output_type":"display_data","data":{{"image/png":"{png}"}}}}]}}]}}"#
    );
    let got = notebook(&b, &json);
    let text = got.ok();
    assert!(
        text.lines().any(|l| l == "(image output, PNG, 12 KiB)"),
        "{text}"
    );
    assert!(!text.contains("AAAA"), "{text}");
}

// T-FIL-25-3
#[test]
fn a_mark_and_a_null_output_do_not_break_the_read() {
    let b = bench();
    let json = r#"{"cells":[{"cell_type":"code","source":"x = 1","outputs":[null]}]}"#;
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(json.as_bytes());
    b.fs.put_bytes("f1", "n.ipynb", &bytes);
    let got = b.run("read_file", r#"{"path":"Design/n.ipynb"}"#);
    let text = got.ok();
    assert!(text.contains("x = 1"), "{text}");
    assert!(!text.contains("-- Output --"), "{text}");
}
