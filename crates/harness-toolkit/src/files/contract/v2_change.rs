// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rows 17 to 28 of the second suite: what changes are refused, guarded
//! writes, moves and undos.

use super::super::super::{WriteOpts, READ_MAX};
use super::super::{call, err, wait};
use super::{design, put_if, version, BenchV2, Meddle, Moment, Row};
use harness_core::kits::files_errors as code;
use harness_core::AppId;

pub(super) fn rows<B: BenchV2>() -> Vec<Row<B>> {
    vec![
        ("nul_past_the_sample_reads_but_does_not_change", nul::<B>),
        ("utf16_with_a_mark_reads_and_refuses_changes", utf16::<B>),
        ("a_utf8_mark_stays_in_the_text", mark::<B>),
        ("a_failed_write_leaves_the_old_file", failed::<B>),
        ("write_if_with_an_old_version_is_stale", stale::<B>),
        ("write_if_create_never_replaces", create::<B>),
        ("two_contents_never_share_a_version", versions::<B>),
        ("a_write_over_the_size_limit_is_too_large", too_large::<B>),
        (
            "case_only_rename_is_allowed_on_a_case_blind_store",
            case_only::<B>,
        ),
        ("a_destination_that_appears_is_never_replaced", appears::<B>),
        (
            "undo_restores_the_exact_bytes_of_a_crlf_file",
            crlf_undo::<B>,
        ),
        ("undos_out_of_order_are_refused", out_of_order::<B>),
    ]
}

fn append() -> WriteOpts {
    WriteOpts {
        append: true,
        ..WriteOpts::default()
    }
}

fn kept() -> WriteOpts {
    WriteOpts {
        keep: true,
        ..WriteOpts::default()
    }
}

fn nul<B: BenchV2>(b: &B) -> Option<&'static str> {
    let mut bytes = vec![b'a'; 9000];
    bytes.extend_from_slice(b"\0tail\n");
    b.put_bytes("f1", "late.txt", &bytes);
    let opened = wait(b.open(&design("late.txt"), READ_MAX)).expect("read past the sample");
    assert!(opened.text.ends_with("\0tail\n"));
    assert_eq!(
        err(put_if(b, "late.txt", "more", append(), 1)),
        code::NOT_TEXT
    );
    assert_eq!(b.bytes("f1", "late.txt"), Some(bytes));
    None
}

fn utf16<B: BenchV2>(b: &B) -> Option<&'static str> {
    let mut bytes = vec![0xFF, 0xFE];
    for u in "hi\n".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    b.put_bytes("f1", "wide.txt", &bytes);
    let opened = wait(b.open(&design("wide.txt"), READ_MAX)).expect("a UTF-16 read");
    assert_eq!(opened.text, "hi\n");
    assert!(opened.utf16);
    assert_eq!(err(put_if(b, "wide.txt", "x", append(), 1)), code::NOT_TEXT);
    assert_eq!(
        err(put_if(b, "wide.txt", "x", WriteOpts::default(), 2)),
        code::NOT_TEXT
    );
    assert_eq!(b.bytes("f1", "wide.txt"), Some(bytes));
    None
}

fn mark<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put_bytes("f1", "m.txt", b"\xEF\xBB\xBFhello\n");
    let opened = wait(b.open(&design("m.txt"), READ_MAX)).expect("read");
    assert_eq!(opened.text, "\u{feff}hello\n");
    assert!(!opened.utf16);
    None
}

fn failed<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "old\n");
    if !b.meddle(Moment::Staged, Meddle::Fail) {
        return Some("meddle");
    }
    assert!(put_if(b, "a.md", "new\n", WriteOpts::default(), 1).is_err());
    assert_eq!(b.bytes("f1", "a.md").as_deref(), Some(&b"old\n"[..]));
    None
}

fn stale<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "one\n");
    let v1 = version(b, "a.md").expect("a version");
    b.put("f1", "a.md", "two\n");
    let opts = WriteOpts {
        expected: Some(v1),
        ..WriteOpts::default()
    };
    assert_eq!(err(put_if(b, "a.md", "mine\n", opts, 1)), code::STALE);
    assert_eq!(b.bytes("f1", "a.md").as_deref(), Some(&b"two\n"[..]));
    None
}

fn create<B: BenchV2>(b: &B) -> Option<&'static str> {
    let opts = WriteOpts {
        create: true,
        ..WriteOpts::default()
    };
    put_if(b, "new.md", "first\n", opts.clone(), 1).expect("created");
    assert_eq!(err(put_if(b, "new.md", "second\n", opts, 2)), code::STALE);
    assert_eq!(b.bytes("f1", "new.md").as_deref(), Some(&b"first\n"[..]));
    None
}

fn versions<B: BenchV2>(b: &B) -> Option<&'static str> {
    let mut seen = Vec::new();
    for i in 0..20u32 {
        let v = put_if(
            b,
            "a.md",
            &format!("text {i}\n"),
            WriteOpts::default(),
            i + 1,
        )
        .expect("written");
        assert_eq!(Some(v.clone()), version(b, "a.md"));
        assert!(!seen.contains(&v), "version {v:?} came twice");
        seen.push(v);
    }
    None
}

fn too_large<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "old\n");
    let huge = "x".repeat(READ_MAX + 1);
    assert_eq!(
        err(put_if(b, "a.md", &huge, WriteOpts::default(), 1)),
        code::TOO_LARGE
    );
    assert_eq!(b.bytes("f1", "a.md").as_deref(), Some(&b"old\n"[..]));
    None
}

fn case_only<B: BenchV2>(b: &B) -> Option<&'static str> {
    if !b.case_blind("f1") {
        return Some("case_blind");
    }
    b.put("f1", "Notes.md", "n\n");
    b.put("f1", "other.md", "o\n");
    wait(b.rename_with(&design("Notes.md"), &design("notes.md"), &call(1), true))
        .expect("a case-only rename");
    let names: Vec<String> = wait(b.list(&design("")))
        .expect("list")
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert!(names.contains(&"notes.md".to_owned()), "{names:?}");
    assert!(!names.contains(&"Notes.md".to_owned()), "{names:?}");
    let onto = wait(b.rename_with(&design("other.md"), &design("NOTES.md"), &call(2), true));
    assert_eq!(err(onto), code::EXISTS);
    None
}

fn appears<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "mine\n");
    let theirs = Meddle::Put {
        folder: "f1",
        path: "b.md",
        text: "theirs\n",
    };
    if !b.meddle(Moment::Checked, theirs) {
        return Some("meddle");
    }
    let moved = wait(b.rename_with(&design("a.md"), &design("b.md"), &call(1), true));
    assert_eq!(err(moved), code::EXISTS);
    assert_eq!(b.bytes("f1", "b.md").as_deref(), Some(&b"theirs\n"[..]));
    assert_eq!(b.bytes("f1", "a.md").as_deref(), Some(&b"mine\n"[..]));
    None
}

fn crlf_undo<B: BenchV2>(b: &B) -> Option<&'static str> {
    let old = b"one\r\ntwo\r\n".to_vec();
    b.put_bytes("f1", "w.txt", &old);
    put_if(b, "w.txt", "other\n", kept(), 1).expect("written");
    wait(b.undo(&AppId::from("chat"), &call(1))).expect("undone");
    assert_eq!(b.bytes("f1", "w.txt"), Some(old));
    None
}

fn out_of_order<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "zero\n");
    put_if(b, "a.md", "one\n", kept(), 1).expect("first");
    put_if(b, "a.md", "two\n", kept(), 2).expect("second");
    let app = AppId::from("chat");
    assert_eq!(err(wait(b.undo(&app, &call(1)))), code::CHANGED_SINCE);
    wait(b.undo(&app, &call(2))).expect("the later one first");
    wait(b.undo(&app, &call(1))).expect("then the earlier");
    assert_eq!(b.bytes("f1", "a.md").as_deref(), Some(&b"zero\n"[..]));
    None
}
