// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session's `Attachments` folder through the tools.

mod files_common;

use files_common::*;
use harness_core::*;

fn report(text: &str) -> Block {
    Block::Attachment(Attachment {
        blob: BlobId::from("blb_1"),
        name: "report.txt".into(),
        media_type: "text/plain".into(),
        bytes: text.len() as u64,
        text: Some(text.into()),
        width: None,
        height: None,
    })
}

// T-FIL-26-2
#[test]
fn the_attachments_folder_is_read_only() {
    let b = bench();
    let s = SessionId::from(b.session.as_str());
    b.kit.attached(&s, &[report("Cost: 12.\n")]);
    assert!(b.kit.has_attachments(&s));
    let read = b.run("read_file", r#"{"path":"Attachments/report.txt"}"#);
    assert_eq!(
        read.ok(),
        "Attachments/report.txt, lines 1 to 1 of 1.\nCost: 12.\n"
    );
    let root = b.run("list_dir", r#"{"path":""}"#);
    assert!(
        root.ok().contains("Attachments/ (read only)\n"),
        "{}",
        root.text
    );
    // Refused in access: nothing is asked.
    let got = b.run("write_file", r#"{"path":"Attachments/x.txt","text":"a"}"#);
    assert_eq!(got.code(), "files.read_only");
    assert_eq!(got.text, "Attachments is linked for reading only.");
    assert!(got.access.is_none());
}

#[test]
fn the_attachments_folder_wins_over_a_folder_linked_by_that_name() {
    let b = bench();
    b.fs.link("chat", "f3", "Attachments", false);
    b.fs.put("f3", "report.txt", "Linked.\n");
    let s = SessionId::from(b.session.as_str());
    b.kit.attached(&s, &[report("Cost: 12.\n")]);
    let read = b.run("read_file", r#"{"path":"Attachments/report.txt"}"#);
    assert_eq!(
        read.ok(),
        "Attachments/report.txt, lines 1 to 1 of 1.\nCost: 12.\n"
    );
}
