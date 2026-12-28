// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract's clipboard rows.

use super::{insert, Bench, ClipboardWrite, InsertMethod, Posted, METHODS};
use crate::dictation::sink::ClipboardEnd;

pub(super) fn unconfirmed<B: Bench>(b: &B) {
    let sink = b.sink();
    b.force(&sink, InsertMethod::Paste);
    b.reads_at(&sink, &[]);
    let done = insert(b, &sink, "hello").unwrap_or_else(|e| panic!("{}", e.code));
    assert_eq!(done.method, InsertMethod::Paste);
    assert!(!done.confirmed, "no read was seen: not confirmed");
    let typed = b
        .key_log(&sink)
        .into_iter()
        .any(|k| matches!(k, Posted::Stroke(_)));
    assert!(!typed, "no later method ran after an unconfirmed paste");
}

pub(super) fn ours<B: Bench>(b: &B) {
    let sink = b.sink();
    b.set_clipboard(&sink, Some("OLD"));
    b.force(&sink, InsertMethod::Paste);
    let done = insert(b, &sink, "hello").unwrap_or_else(|e| panic!("{}", e.code));
    assert!(done.confirmed, "the target read the paste");
    assert_eq!(done.clipboard, Some(ClipboardEnd::Restored));
    assert_eq!(b.clipboard_text(&sink).as_deref(), Some("OLD"));

    let sink = b.sink();
    b.set_clipboard(&sink, Some("OLD"));
    b.force(&sink, InsertMethod::Paste);
    b.external_write(&sink, 100, "NEW");
    let done = insert(b, &sink, "hello").unwrap_or_else(|e| panic!("{}", e.code));
    let now = b.clipboard_text(&sink);
    assert!(
        now.as_deref() == Some("NEW") && done.clipboard == Some(ClipboardEnd::Changed),
        "restored over a newer clipboard: {now:?}"
    );
}

pub(super) fn empty<B: Bench>(b: &B) {
    let sink = b.sink();
    b.force(&sink, InsertMethod::Paste);
    let done = insert(b, &sink, "hello").unwrap_or_else(|e| panic!("{}", e.code));
    assert_eq!(done.clipboard, Some(ClipboardEnd::Restored));
    assert_eq!(
        b.clipboard_text(&sink),
        None,
        "an empty clipboard is cleared"
    );
    assert_eq!(b.clipboard_log(&sink).last(), Some(&ClipboardWrite::Clear));
}

pub(super) fn two<B: Bench>(b: &B) {
    let sink = b.sink();
    b.set_clipboard(&sink, Some("OLD"));
    b.force(&sink, InsertMethod::Paste);
    for text in ["one", "two"] {
        insert(b, &sink, text).unwrap_or_else(|e| panic!("{text}: {}", e.code));
    }
    assert_eq!(b.clipboard_text(&sink).as_deref(), Some("OLD"));
    assert_eq!(b.field_text(&sink), "onetwo|");
}

pub(super) fn untouched<B: Bench>(b: &B) {
    for m in METHODS.into_iter().filter(|m| *m != InsertMethod::Paste) {
        let sink = b.sink();
        b.set_clipboard(&sink, Some("OLD"));
        b.force(&sink, m.clone());
        insert(b, &sink, "a\nb").unwrap_or_else(|e| panic!("{m:?}: {}", e.code));
        assert!(
            b.clipboard_log(&sink).is_empty(),
            "{m:?} wrote the clipboard"
        );
        assert_eq!(b.clipboard_text(&sink).as_deref(), Some("OLD"));
        let chord = b.key_log(&sink).contains(&Posted::Paste);
        assert!(!chord, "{m:?} posted the paste chord");
    }
}
