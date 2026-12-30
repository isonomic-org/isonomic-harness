// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn text(s: &str) -> Stroke {
    Stroke::Text(s.encode_utf16().collect())
}

/// T-DIC-17-1
#[test]
fn key_strokes_split_at_twenty_units() {
    let s = format!("abcdefghijklmnopqrs{}z", '\u{1F600}');
    let got = key_strokes(&s);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], text("abcdefghijklmnopqrs"));
    assert_eq!(got[1], text("\u{1F600}z"));
    match &got[1] {
        Stroke::Text(u) => assert_eq!(u.len(), 3),
        other => panic!("{other:?}"),
    }
}

/// T-DIC-17-2
#[test]
fn key_strokes_line_breaks() {
    let got = key_strokes("a\r\nb\nc\rd");
    let want = vec![
        text("a"),
        Stroke::LineBreak,
        text("b"),
        Stroke::LineBreak,
        text("c"),
        Stroke::LineBreak,
        text("d"),
    ];
    assert_eq!(got, want);
}

#[test]
fn long_text_is_cut_every_twenty_units() {
    let got = key_strokes(&"x".repeat(45));
    let lens: Vec<usize> = got
        .iter()
        .map(|s| match s {
            Stroke::Text(u) => u.len(),
            Stroke::LineBreak => 0,
        })
        .collect();
    assert_eq!(lens, [20, 20, 5]);
    assert!(key_strokes("").is_empty());
    assert_eq!(key_strokes("\n\n"), [Stroke::LineBreak, Stroke::LineBreak]);
}
