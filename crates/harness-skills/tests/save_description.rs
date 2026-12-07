// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The description of a `skill_save` call (`docs/skills.md`): which spaces
//! fold to one, which stay the character they are, and what is refused.

use harness_core::*;
use harness_skills::errors;
use harness_skills::save::Draft;

const TEXT: &str = "# Fix a failing test\n\n1. Run it alone.\n2. Read the first error.\n";

fn input(name: &str, description: &str, text: &str) -> Value {
    Value::object([
        ("name", Value::from(name)),
        ("description", Value::from(description)),
        ("text", Value::from(text)),
    ])
}

#[test]
fn a_description_is_one_line_of_what_shows() {
    // Spaces, tabs and line breaks fold to one space each.
    let call = input("fix-tests", "  Find\twhy\r\n a test\n\nfails. ", TEXT);
    let draft = Draft::read(&call).unwrap();
    assert_eq!(draft.description, "Find why a test fails.");
    assert_eq!(draft.preview()[1].value, "Find why a test fails.");
    // No other space folds: each stays the character the person was
    // shown, next to a plain space and in a run of its own.
    for c in [
        '\u{a0}', '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}',
        '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200a}', '\u{202f}',
        '\u{205f}', '\u{3000}',
    ] {
        let said = format!("Find{c}why {c} a{c}{c}test\t{c}\nfails.");
        let kept = format!("Find{c}why {c} a{c}{c}test {c} fails.");
        let draft = Draft::read(&input("fix-tests", &said, TEXT)).unwrap();
        assert_eq!(draft.description, kept, "{c:?}");
        assert_eq!(draft.preview()[1].value, kept, "{c:?}");
        assert!(draft.document().contains(&kept), "{c:?}");
    }
    // At the ends of either field any space is dropped before the person
    // is asked, so what is shown is what is stored; spaces alone are no
    // description.
    let ends = " \u{a0}Find\u{a0}why.\u{3000}\n";
    let draft = Draft::read(&input("fix-tests", ends, ends)).unwrap();
    assert_eq!(draft.description, "Find\u{a0}why.");
    assert_eq!(draft.text, "Find\u{a0}why.");
    assert_eq!(draft.preview()[1].value, "Find\u{a0}why.");
    let document = draft.document();
    let stored = harness_skills::header::read(&document).unwrap();
    assert_eq!(stored.header.description.as_deref(), Some("Find\u{a0}why."));
    assert_eq!(stored.body, "Find\u{a0}why.");
    for blank in ["", " \t\n", "\u{a0}", " \u{3000} \u{2003}\n"] {
        let (code, why) = Draft::read(&input("fix-tests", blank, TEXT)).unwrap_err();
        assert_eq!(code, errors::INVALID, "{blank:?}");
        assert!(why.starts_with("description says what"), "{blank:?}");
    }
    // A separator that is no line break, or a lone carriage return, is
    // refused and never folded: the person would not see it was there.
    for c in ['\u{2028}', '\u{2029}', '\u{85}', '\r', '\u{b}', '\u{c}'] {
        let call = input("fix-tests", &format!("Find why{c}a test fails."), TEXT);
        let (code, _) = Draft::read(&call).unwrap_err();
        assert_eq!(code, errors::INVALID, "{c:?}");
        let call = input("fix-tests", &format!("Find why a test fails.{c}"), TEXT);
        assert!(Draft::read(&call).is_err(), "{c:?}");
    }
}
