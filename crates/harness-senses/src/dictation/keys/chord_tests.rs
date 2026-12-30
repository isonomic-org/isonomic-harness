// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn code(chord: &str) -> Result<String, &'static str> {
    validate(chord).map(|c| c.to_string()).map_err(|e| e.code)
}

// T-DIC-03-1
#[test]
fn validate_refuses_plain_and_reserved_chords() {
    assert_eq!(code("v"), Err(errors::KEY_PLAIN));
    assert_eq!(code("command+c"), Err(errors::KEY_RESERVED));
    assert_eq!(code("option+space"), Ok("option+space".into()));
    assert_eq!(code("fn"), Ok("fn".into()));
    assert_eq!(
        code("control+option+shift+space"),
        Err(errors::KEY_TOO_MANY)
    );
    // Written in any order and case: one canonical form.
    assert_eq!(
        code(" Space + SHIFT+option"),
        Ok("option+shift+space".into())
    );
    assert_eq!(code("f5"), Ok("f5".into()));
    assert_eq!(code("escape"), Ok("escape".into()));
    assert_eq!(code("option+hyper"), Err(errors::KEY_UNKNOWN));
    assert_eq!(
        code("left_shift+right_shift"),
        Ok("left_shift+right_shift".into())
    );
    assert_eq!(code("left_shift+right_shift+a"), Err(errors::KEY_UNKNOWN));
    assert_eq!(code("shift+command+4"), Err(errors::KEY_RESERVED));
    assert_eq!(code("control+space"), Err(errors::KEY_RESERVED));
}

// T-DIC-03-2
#[test]
fn modifier_only_prefix_conflict() {
    let set = [
        (Binding::Dictate, validate("option").unwrap()),
        (Binding::DictatePolish, validate("option+shift").unwrap()),
    ];
    let e = validate_set(&set).unwrap_err();
    assert_eq!(e.code, errors::KEY_CONFLICT);
    assert_eq!(e.bindings, vec![Binding::Dictate, Binding::DictatePolish]);
    let same = [
        (Binding::Dictate, validate("escape").unwrap()),
        (Binding::Cancel, validate("escape").unwrap()),
    ];
    assert_eq!(
        validate_set(&same).unwrap_err().bindings,
        vec![Binding::Dictate, Binding::Cancel]
    );
    assert_eq!(validate_set(&default_set()), Ok(()));
}

// T-DIC-04-1
#[test]
fn key_health_thresholds() {
    let option = validate("option+space").unwrap();
    let fn_space = validate("fn+space").unwrap();
    let states = |c: &Chord| [0, 2_999, 3_000].map(|ms| key_health(c, ms));
    assert_eq!(
        states(&option),
        [KeyState::Ok, KeyState::Ok, KeyState::Fallback]
    );
    assert_eq!(
        states(&fn_space),
        [KeyState::Ok, KeyState::Ok, KeyState::Blocked]
    );
}
