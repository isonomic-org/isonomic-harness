// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Revision 15: the dictation items round trip, match the schema and say
//! their revision; an app's dictation data is checked against its limits.

mod common;

use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_testkit::schema_check;

fn line(json: &str) -> SessionEvent {
    serde_json::from_str(json).unwrap()
}

#[test]
fn the_dictation_items_are_revision_fifteen() {
    let schema = common::bundle(JSON_SCHEMA, SCHEMA_PARTS);
    let check = |l: &str| schema_check::check(&schema, &serde_json::from_str(l).unwrap());
    let lines = [
        r#"{"session":"ses_1","seq":4,"at":1,"type":"capture.end","capture":"cap_1","reason":"stopped","duration_ms":2400,"speech_ms":1800,"segments":3,"ready_ms":80,"evidence":{"kind":"model_detected","language":"en"}}"#,
        r#"{"session":"ses_1","seq":4,"at":1,"type":"capture.end","capture":"cap_1","reason":"stopped","duration_ms":900,"speech_ms":0,"segments":0,"empty":"mic_silent"}"#,
        r#"{"session":"ses_1","seq":5,"at":1,"type":"capture.delivered","capture":"cap_1","app":{"id":"org.example.mail","name":"Mail"},"method":"element","chars":29,"outcome":"inserted","polish":"rules","text":"We ship on Friday. Tell Ana. ","field":"text area","style":"sentences","language":"en"}"#,
        r#"{"session":"ses_1","seq":6,"at":1,"type":"capture.delivered","capture":"cap_1","method":"paste","chars":5,"outcome":"unconfirmed","polish":"rules_fallback","text":"Hello","polish_fail":"length","style":"chat","tone":"casual","clipboard":"restored","redelivery":true,"lost_ms":120}"#,
        r#"{"session":"ses_1","seq":7,"at":1,"type":"capture.redacted","capture":"cap_1"}"#,
    ];
    for l in lines {
        assert_eq!(check(l), Ok(()), "{l}");
        assert_eq!(line(l).revision(), 15, "{l}");
        assert_eq!(serde_json::to_string(&line(l)).unwrap(), l);
    }
    // Revision 3's delivery stays revision 3.
    let old = r#"{"session":"ses_1","seq":5,"at":1,"type":"capture.delivered","capture":"cap_1","chars":0,"outcome":"refused","polish":"rules","text":"Hi. "}"#;
    assert_eq!(check(old), Ok(()));
    assert_eq!(line(old).revision(), 3);
    assert_eq!(line(old).event.type_name(), "capture.delivered");
    assert_eq!(line(lines[4]).event.type_name(), "capture.redacted");
}

#[test]
fn dictation_spec_limits_are_checked_in_order() {
    let pair = |t: &str, o: &str| (t.to_owned(), o.to_owned());
    let ok = DictationSpec {
        replacements: vec![pair("my address", "1 Example Road\nSpringfield")],
        styles: vec![("org.example.chat".into(), Style::Chat)],
        fillers: Some(vec!["like".into()]),
        languages: vec!["en".into(), "de".into()],
        ..DictationSpec::default()
    };
    assert_eq!(ok.validate(), Ok(()));
    let with = |f: &dyn Fn(&mut DictationSpec)| {
        let mut s = ok.clone();
        f(&mut s);
        s.validate()
    };
    let repl = Err(errors::CAPTURE_REPLACEMENTS);
    assert_eq!(with(&|s| s.replacements.push(pair(" ", "x"))), repl);
    assert_eq!(
        with(&|s| s.replacements.push(pair("MY ADDRESS", "x"))),
        repl
    );
    assert_eq!(with(&|s| s.replacements.push(pair("a\tb", "x"))), repl);
    assert_eq!(with(&|s| s.replacements.push(pair("ab", "x\u{7}"))), repl);
    assert_eq!(
        with(&|s| s.replacements.push(pair(&"a".repeat(61), "x"))),
        repl
    );
    assert_eq!(
        with(&|s| s.replacements.push(pair("ab", &"x".repeat(4001)))),
        repl
    );
    let many: Vec<_> = (0..201).map(|n| pair(&format!("t{n}"), "x")).collect();
    assert_eq!(with(&|s| s.replacements = many.clone()), repl);
    let other = Style::Other("poem".into());
    assert_eq!(
        with(&|s| s.styles.push(("a".into(), other.clone()))),
        Err(errors::CAPTURE_STYLES)
    );
    let options = Err(errors::CAPTURE_OPTIONS);
    assert_eq!(with(&|s| s.fillers = Some(vec!["x".repeat(25)])), options);
    assert_eq!(with(&|s| s.fillers = Some(vec!["x".into(); 65])), options);
    assert_eq!(with(&|s| s.languages = vec!["en".into(); 6]), options);
    // The first broken limit answers.
    assert_eq!(
        with(&|s| {
            s.languages = vec!["en".into(); 6];
            s.replacements.push(pair("", "x"));
        }),
        repl
    );
}
