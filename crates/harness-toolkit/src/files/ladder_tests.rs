// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The ladder's cases.

use super::*;

#[test]
fn replacement_keeps_the_rest_and_line_endings() {
    let got = replace_one("a\n  b  \nc\n", "b", "B");
    assert_eq!(
        got,
        Found::One {
            text: "a\n  B  \nc\n".into(),
            step: Step::Exact,
            line: 2,
            indent: false
        }
    );
    let got = replace_one("a\n  b  \nc\r\n", "b\nc", "B\nC");
    assert_eq!(
        got,
        Found::One {
            // The replacement moves to the first line's indentation.
            text: "a\n  B\n  C\n".into(),
            step: Step::Trim,
            line: 2,
            indent: true
        }
    );
}

#[test]
fn an_exact_edit_keeps_a_crlf_file_crlf() {
    let got = replace_one("a\r\nb\r\nc\r\n", "b", "B1\nB2");
    let Found::One { text, step, .. } = got else {
        panic!("{got:?}")
    };
    assert_eq!(step, Step::Exact);
    assert_eq!(text, "a\r\nB1\r\nB2\r\nc\r\n");
    // A file with no line endings takes the text as it is.
    let got = replace_one("ab", "b", "x\r\ny");
    assert!(matches!(got, Found::One { text, .. } if text == "ax\r\ny"));
}

#[test]
fn the_line_steps_match_the_first_line_after_a_byte_order_mark() {
    let got = replace_one("\u{FEFF}fn main() {  \n}\n", "fn main() {\n", "fn go() {\n");
    let Found::One {
        text, step, line, ..
    } = got
    else {
        panic!("{got:?}")
    };
    assert_eq!((step, line), (Step::TrimEnd, 1));
    assert_eq!(text, "\u{FEFF}fn go() {\n}\n");
}

#[test]
fn an_exact_edit_inside_a_crlf_pair_keeps_the_pair() {
    let got = replace_one("a\r\nb\r\nc\r\n", "\nc", "\nC\nD");
    assert!(
        matches!(&got, Found::One { text, .. } if text == "a\r\nb\r\nC\r\nD\r\n"),
        "{got:?}"
    );
    let got = replace_one("a\r\nb\r\nc", "b\r", "B\nE\r");
    assert!(
        matches!(&got, Found::One { text, .. } if text == "a\r\nB\r\nE\r\nc"),
        "{got:?}"
    );
}

#[test]
fn a_find_with_the_byte_order_mark_still_matches_exactly() {
    let got = replace_one("\u{FEFF}fn main() {}\n", "\u{FEFF}fn main", "\u{FEFF}fn go");
    assert!(
        matches!(&got, Found::One { text, step: Step::Exact, .. } if text == "\u{FEFF}fn go() {}\n"),
        "{got:?}"
    );
    // At the line steps too, the mark on a find is not compared.
    let got = replace_one("\u{FEFF}x  \ny\n", "\u{FEFF}x\n", "B\n");
    assert!(
        matches!(&got, Found::One { text, step: Step::TrimEnd, .. } if text == "\u{FEFF}B\ny\n"),
        "{got:?}"
    );
    // A replacement that brings its own mark to line 1 gives one mark.
    let got = replace_one("\u{FEFF}x  \ny\n", "x\n", "\u{FEFF}z\n");
    assert!(
        matches!(&got, Found::One { text, .. } if text == "\u{FEFF}z\ny\n"),
        "{got:?}"
    );
}

#[test]
fn many_stops_the_ladder() {
    assert_eq!(replace_one("x\ny\nx\n", "x", "z"), Found::Many(vec![1, 3]));
    assert_eq!(
        replace_one(" x \n x \n", "x\n", "z"),
        Found::Many(vec![1, 2])
    );
}

#[test]
fn line_steps_keep_the_file_s_endings() {
    let one = |c: &str, f: &str, r: &str| match replace_one(c, f, r) {
        Found::One { text, .. } => text,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        one("a\r\n b \r\nc\r\n", "b\nc", "B\nC"),
        "a\r\n B\r\n C\r\n"
    );
    assert_eq!(one("a\n b", "b\n", "B"), "a\n B");
    assert_eq!(one("a\n b \nc\n", "b\n", ""), "a\nc\n");
    assert_eq!(one("a\rb \rc", "b", "B"), "a\rB \rc");
}

#[test]
fn overlapping_exact_matches_count_as_places() {
    assert_eq!(replace_one("aaa", "aa", "b"), Found::Many(vec![1, 1]));
    assert_eq!(
        replace_one("x\naa\n", "aa", "b"),
        Found::One {
            text: "x\nb\n".into(),
            step: Step::Exact,
            line: 2,
            indent: false
        }
    );
}

/// A find that matches very many places answers quickly: line numbers
/// come from one pass over the file, not one per match.
#[test]
fn many_matches_in_a_large_file_stay_fast() {
    let content = "e e e e e e e e\r\n".repeat(120_000);
    work::take();
    let Found::Many(lines) = replace_one(&content, "e", "E") else {
        panic!("many places");
    };
    assert_eq!(lines.len(), 960_000);
    assert_eq!((lines[0], lines[8], lines[959_999]), (1, 2, 120_000));
    let steps = work::take();
    // One step per match and per line, a few times over: a pass per
    // match would be about 10^11.
    assert!(
        (960_000..8 * (960_000 + 120_000)).contains(&steps),
        "{steps}"
    );
}

#[test]
fn line_steps_with_a_long_find_stay_fast() {
    // Every start matches all of a long find but its last line: trying
    // each start in turn would cost the file's lines times the find's.
    let content = " x\n".repeat(400_000);
    let find = format!("{}y", "x\n".repeat(20_000));
    work::take();
    assert_eq!(replace_one(&content, &find, "z"), Found::None);
    let steps = work::take();
    // Linear in the file plus the find at each step of the ladder;
    // each start in turn would be about 8 * 10^9.
    assert!(
        (400_000..20 * (400_000 + 20_000)).contains(&steps),
        "{steps}"
    );
    // The same search still finds its places.
    let find = "x\n".repeat(399_999);
    assert_eq!(replace_one(&content, &find, "z"), Found::Many(vec![1, 2]));
    let one = format!("{content}  y \n");
    let Found::One { step, line, .. } = replace_one(&one, "x\ny", "z") else {
        panic!("one place");
    };
    assert_eq!((step, line), (Step::Trim, 400_000));
}

#[test]
fn empty_find_and_no_match_are_none() {
    assert_eq!(replace_one("abc", "", "z"), Found::None);
    assert_eq!(replace_one("abc", "q", "z"), Found::None);
}
