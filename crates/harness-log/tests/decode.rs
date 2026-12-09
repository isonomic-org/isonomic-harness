// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decode errors name the line and the field, a line has a length bound
//! that writing keeps too, and the version 0 migration makes up no values.

use harness_log::*;

const V1: &str = "{\"format\":\"isonomic.session-log\",\"version\":1,\"revision\":0}";
const V0: &str = "{\"format\":\"isonomic.session-log\",\"version\":0}";
const START: &str = "{\"session\":\"ses_1\",\"seq\":1,\"at\":5,\"type\":\"session.start\",\
\"class\":\"interactive\",\"app\":\"chat\",\"principal\":{\"kind\":\"user\"},\
\"preset\":{\"id\":\"chat\",\"version\":1}}";

fn v1(lines: &[&str]) -> String {
    let mut text = format!("{V1}\n{START}\n");
    for l in lines {
        text.push_str(l);
        text.push('\n');
    }
    text
}

fn field(text: &str) -> (usize, String, String) {
    match decode(text) {
        Err(LogError::Field { line, field, error }) => (line, field, error),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_good_generation_still_decodes() {
    let user = "{\"session\":\"ses_1\",\"seq\":2,\"at\":6,\"turn\":\"trn_1\",\"type\":\"user\",\
                \"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}";
    let g = decode(&v1(&[user])).unwrap();
    assert_eq!(g.events.len(), 2);
}

#[test]
fn a_malformed_known_event_names_its_line_and_field() {
    let bad = "{\"session\":\"ses_1\",\"seq\":2,\"at\":6,\"type\":\"user\",\"content\":5}";
    let (line, name, error) = field(&v1(&[bad]));
    assert_eq!((line, name.as_str()), (3, "content"));
    assert!(error.contains("invalid type"), "{error}");

    let missing = "{\"session\":\"ses_1\",\"seq\":2,\"at\":6,\"type\":\"user\"}";
    let (line, name, error) = field(&v1(&[missing]));
    assert_eq!((line, name.as_str()), (3, "content"));
    assert_eq!(error, "missing field `content`");

    let envelope = "{\"session\":\"ses_1\",\"seq\":\"two\",\"at\":6,\"type\":\"user\",\
                    \"content\":[]}";
    assert_eq!(field(&v1(&[envelope])).1, "seq");

    let no_type = "{\"session\":\"ses_1\",\"seq\":2,\"at\":6}";
    assert_eq!(field(&v1(&[no_type])).1, "type");

    // Displayed, the error reads as one line.
    let shown = decode(&v1(&[bad])).unwrap_err().to_string();
    assert!(shown.starts_with("line 3: field `content`: "), "{shown}");
}

#[test]
fn an_unknown_event_type_still_decodes() {
    let newer = "{\"session\":\"ses_1\",\"seq\":2,\"at\":6,\"type\":\"later.thing\",\"x\":1}";
    let g = decode(&v1(&[newer])).unwrap();
    assert_eq!(g.events[1].event.type_name(), "later.thing");
}

#[test]
fn a_line_that_is_not_json_names_its_line() {
    assert!(matches!(
        decode(&v1(&["{not json"])),
        Err(LogError::Line { line: 3, .. })
    ));
}

#[test]
fn a_line_over_the_bound_is_refused_unparsed() {
    let long = format!("{{\"pad\":\"{}\"}}", "x".repeat(LINE_MAX));
    match decode(&v1(&[&long])) {
        Err(LogError::LineTooLong { line, bytes, max }) => {
            assert_eq!((line, bytes, max), (3, long.len(), LINE_MAX));
        }
        other => panic!("{other:?}"),
    }
    // The bound is far above any real event.
    const { assert!(LINE_MAX >= 16 * 65_536) };
}

#[test]
fn the_v0_migration_makes_up_no_values() {
    let v0 = |row: &str| format!("{V0}\n{row}\n");
    let no_ts = "{\"session\":\"ses_v0\",\"seq\":1,\"kind\":\"turn_start\",\"cause\":\"user\"}";
    let (line, name, error) = field(&v0(no_ts));
    assert_eq!((line, name.as_str()), (2, "ts"));
    assert!(error.contains("version 0"), "{error}");

    let no_kind = "{\"session\":\"ses_v0\",\"seq\":1,\"ts\":1}";
    assert_eq!(field(&v0(no_kind)).1, "kind");
    let empty_kind = "{\"session\":\"ses_v0\",\"seq\":1,\"ts\":1,\"kind\":\"\"}";
    assert_eq!(field(&v0(empty_kind)).1, "kind");

    let no_text =
        "{\"session\":\"ses_v0\",\"seq\":1,\"ts\":1,\"turn\":\"trn_v0\",\"kind\":\"user\"}";
    assert_eq!(field(&v0(no_text)).1, "text");
    let no_stop = "{\"session\":\"ses_v0\",\"seq\":1,\"ts\":1,\"turn\":\"trn_v0\",\
                   \"step\":\"stp_v0\",\"kind\":\"assistant\",\"text\":\"Hi\"}";
    assert_eq!(field(&v0(no_stop)).1, "stop");

    assert_eq!(
        migrate::step_checked(0, serde_json::json!({"seq": 1})),
        Err(migrate::StepError::Missing("ts"))
    );
    assert_eq!(
        migrate::step_checked(1, serde_json::json!({})),
        Err(migrate::StepError::NoMigration(1))
    );
}

#[test]
fn an_event_over_the_bound_is_refused_before_it_is_written() {
    let title = "{\"session\":\"ses_1\",\"seq\":2,\"at\":6,\"type\":\"title\",\
\"title\":\"Hi\",\"source\":\"user\"}";
    let mut e = decode(&v1(&[title])).unwrap().events.remove(1);
    assert_eq!(check_event(&e), Ok(()));
    // Exactly at the bound is written and read back.
    let fixed = json_len(&e) - 2;
    let harness_core::Event::Title(t) = &mut e.event else {
        panic!("a title")
    };
    t.title = "x".repeat(LINE_MAX - fixed);
    assert_eq!(json_len(&e), LINE_MAX);
    assert_eq!(check_event(&e), Ok(()));
    assert!(decode(&encode(std::slice::from_ref(&e))).is_ok());
    // One byte more is refused, and the error says which event and why.
    let harness_core::Event::Title(t) = &mut e.event else {
        panic!("a title")
    };
    t.title.push('x');
    let err = check_event(&e).unwrap_err();
    assert_eq!(
        err,
        LogError::EventTooLong {
            seq: 2,
            kind: "title".into(),
            bytes: LINE_MAX + 1,
            max: LINE_MAX,
        }
    );
    assert_eq!(
        err.to_string(),
        format!(
            "event 2 (title) takes {} bytes, more than the {LINE_MAX} a log line may",
            LINE_MAX + 1
        )
    );
    // That is the line decode would refuse.
    assert!(matches!(
        decode(&encode(&[e])),
        Err(LogError::LineTooLong { line: 2, .. })
    ));
}
