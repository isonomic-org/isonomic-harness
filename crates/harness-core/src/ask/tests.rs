// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn v(text: &str) -> Value {
    serde_json::from_str(text).expect("test JSON")
}

fn reason(name: &str, text: &str) -> String {
    validate(name, &v(text)).expect_err("refused").reason
}

const FORM: &str = r#"{"title": "Book the table", "description": "For Friday's dinner.",
 "fields": [{"name": "name", "label": "Name on the booking", "kind": "text", "required": true, "placeholder": "Full name"},
            {"name": "email", "label": "Email", "kind": "email"},
            {"name": "guests", "label": "Guests", "kind": "number"},
            {"name": "seating", "label": "Seating", "kind": "select", "options": ["Inside", "Terrace"]},
            {"name": "course", "label": "Menu", "kind": "choice", "options": ["Set menu", "A la carte"]},
            {"name": "cake", "label": "Bring a cake", "kind": "checkbox"}],
 "submit_label": "Book"}"#;
const DECISIONS: &str = r#"{"decisions": [{"id": "invoice", "title": "Send the invoice today?", "detail": "It is due on Monday.", "primary": "Send", "secondary": "Wait"},
 {"id": "reminder", "title": "Remind the client?", "primary": "Remind", "secondary": "Leave it"}]}"#;
const TIME_SLOT: &str = r#"{"label": "Start time", "first_hour": 9, "last_hour": 17, "step_minutes": 30, "length_minutes": 45, "booked": [600, 630]}"#;
const PERIOD: &str = r#"{"label": "Report period", "today": "2026-11-28", "earliest": "2026-01-01", "latest": "2026-12-31"}"#;
const AMOUNT: &str = r#"{"label": "Monthly budget", "min": 0, "max": 5000, "step": 50, "decimals": 2, "unit": "EUR", "unit_position": "after"}"#;

const NAMES: [&str; 5] = [
    "ask_form",
    "ask_decisions",
    "ask_time_slot",
    "ask_period",
    "ask_amount",
];

#[test]
fn the_set_is_the_five_ask_tools_and_not_ask_user() {
    let names: Vec<&str> = ASK_SPECS.iter().map(|s| s.name).collect();
    assert_eq!(names, NAMES);
    assert!(ask_spec("ask_user").is_none());
    assert_eq!(ask_spec("ask_form").map(|s| s.name), Some("ask_form"));
}

#[test]
fn every_schema_is_a_strict_object_with_no_fallback_text() {
    for s in ASK_SPECS {
        assert_eq!(json::parse(s.schema).unwrap(), v(s.schema), "{}", s.name);
        assert_eq!(json::parse(s.answer).unwrap(), v(s.answer), "{}", s.name);
        let schema = s.schema_value();
        assert_eq!(schema.get("type").and_then(Value::as_str), Some("object"));
        assert_eq!(
            schema.get("additionalProperties"),
            Some(&Value::Bool(false))
        );
        let props = schema.get("properties").expect("properties");
        assert!(props.get("fallback_text").is_none(), "{}", s.name);
        assert!(s.description.chars().count() <= 140, "{}", s.name);
        assert_eq!(s.since_revision, 1);
    }
}

/// Every array has maxItems and every string maxLength, as display specs.
fn bounded(schema: &Value, at: &str) {
    match schema.get("type").and_then(Value::as_str) {
        Some("array") => {
            assert!(schema.get("maxItems").is_some(), "{at} has no maxItems");
            bounded(schema.get("items").expect("items"), &format!("{at}[]"));
        }
        Some("string") if schema.get("enum").is_none() => {
            assert!(schema.get("maxLength").is_some(), "{at} has no maxLength");
        }
        Some("object") => {
            if let Some(Value::Object(props)) = schema.get("properties") {
                for (k, sub) in props {
                    bounded(sub, &format!("{at}.{k}"));
                }
            }
        }
        _ => {}
    }
}

#[test]
fn every_array_and_string_is_bounded() {
    for s in ASK_SPECS {
        bounded(&s.schema_value(), s.name);
        bounded(&s.answer_value(), s.name);
    }
}

#[test]
fn every_answer_schema_has_the_same_envelope() {
    for s in ASK_SPECS {
        let a = s.answer_value();
        assert_eq!(a.get("type").and_then(Value::as_str), Some("object"));
        assert_eq!(a.get("additionalProperties"), Some(&Value::Bool(false)));
        assert_eq!(a.get("required"), Some(&v(r#"["answered"]"#)), "{}", s.name);
        let props = a.get("properties").expect("properties");
        let keys: Vec<&str> = match props {
            Value::Object(m) => m.keys().map(String::as_str).collect(),
            _ => Vec::new(),
        };
        assert_eq!(keys, ["answered", "reason", "values"], "{}", s.name);
        assert_eq!(props.get("answered"), Some(&v(r#"{"type": "boolean"}"#)));
        assert_eq!(
            props.get("reason"),
            Some(&v(r#"{"type": "string", "enum": ["skipped", "moved_on"]}"#))
        );
        let values = props.get("values").expect("values");
        assert_eq!(values.get("type").and_then(Value::as_str), Some("object"));
        // The envelope's shapes without an answer read for every tool.
        for text in [
            r#"{"answered": false, "reason": "skipped"}"#,
            r#"{"answered": false, "reason": "moved_on"}"#,
        ] {
            assert_eq!(validate_answer(s.name, &v(text)), Ok(()), "{}", s.name);
        }
        let bad = |text: &str| validate_answer(s.name, &v(text)).unwrap_err().reason;
        assert_eq!(
            bad(r#"{"answered": false}"#),
            format!("{}: reason is required when answered is false", s.name)
        );
        assert_eq!(
            bad(r#"{"answered": true}"#),
            format!("{}: values is required when answered is true", s.name)
        );
        assert_eq!(
            bad(r#"{"answered": false, "reason": "timer"}"#),
            format!("{}: reason must be one of skipped, moved_on", s.name)
        );
    }
    let answers = [
        (
            "ask_form",
            r#"{"answered": true, "values": {"name": "Ana", "cake": true}}"#,
        ),
        (
            "ask_decisions",
            r#"{"answered": true, "values": {"invoice": "primary"}}"#,
        ),
        (
            "ask_time_slot",
            r#"{"answered": true, "values": {"start_minutes": 570}}"#,
        ),
        (
            "ask_period",
            r#"{"answered": true, "values": {"start": "2026-11-01", "end": "2026-11-30"}}"#,
        ),
        (
            "ask_amount",
            r#"{"answered": true, "values": {"value": 1250.5}}"#,
        ),
    ];
    for (name, text) in answers {
        assert_eq!(validate_answer(name, &v(text)), Ok(()), "{name}");
    }
    assert_eq!(
        validate_answer(
            "ask_time_slot",
            &v(r#"{"answered": true, "values": {"start": 570}}"#)
        )
        .unwrap_err()
        .reason,
        "ask_time_slot: values.start_minutes is required"
    );
    assert_eq!(
        validate_answer(
            "ask_form",
            &v(r#"{"answered": true, "values": {}, "reason": "skipped"}"#)
        )
        .unwrap_err()
        .reason,
        "ask_form: reason is not allowed when answered is true"
    );
    assert!(validate_answer("ask_user", &v(r#"{"answered": true, "values": {}}"#)).is_err());
}

#[test]
fn each_example_call_is_valid() {
    for (name, text) in NAMES
        .iter()
        .zip([FORM, DECISIONS, TIME_SLOT, PERIOD, AMOUNT])
    {
        assert_eq!(validate(name, &v(text)), Ok(()), "{name}");
    }
}

#[test]
fn a_bad_call_gets_a_reason_naming_the_field() {
    assert_eq!(
        reason(
            "ask_form",
            r#"{"fields": [{"name": "a", "label": "A", "kind": "text"}]}"#
        ),
        "ask_form: title is required"
    );
    assert_eq!(
        reason(
            "ask_form",
            r#"{"title": "T", "fields": [{"name": "a", "label": "A", "kind": "password"}]}"#
        ),
        "ask_form: fields[0].kind must be one of text, email, number, note, select, choice, checkbox"
    );
    assert_eq!(
        reason(
            "ask_form",
            r#"{"title": "T", "fields": [{"name": "a", "label": "A", "kind": "text", "secret": true}]}"#
        ),
        "ask_form: fields[0] has a field \"secret\" that is not allowed"
    );
    let seven = (0..7)
        .map(|i| format!(r#"{{"name": "f{i}", "label": "F", "kind": "text"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        reason(
            "ask_form",
            &format!(r#"{{"title": "T", "fields": [{seven}]}}"#)
        ),
        "ask_form: fields has 7 items; at most 6"
    );
    assert_eq!(
        reason("ask_decisions", r#"{"decisions": []}"#),
        "ask_decisions: decisions needs at least 1 items"
    );
    assert_eq!(
        reason(
            "ask_decisions",
            r#"{"decisions": [{"id": "a", "title": "A?", "primary": "A much longer label than fits", "secondary": "No"}]}"#
        ),
        "ask_decisions: decisions[0].primary is 29 characters; at most 24"
    );
    assert_eq!(
        reason(
            "ask_time_slot",
            r#"{"label": "Start", "first_hour": 9, "last_hour": 17, "step_minutes": 20, "length_minutes": 30, "booked": []}"#
        ),
        "ask_time_slot: step_minutes must be one of 15, 30, 60"
    );
    assert_eq!(
        reason(
            "ask_time_slot",
            r#"{"label": "Start", "first_hour": 9, "last_hour": 24, "step_minutes": 30, "length_minutes": 30, "booked": []}"#
        ),
        "ask_time_slot: last_hour must be at most 23"
    );
    assert_eq!(
        reason("ask_period", r#"{"label": "Period", "today": "28 Nov"}"#),
        "ask_period: today must be at least 10 characters"
    );
    assert_eq!(
        reason(
            "ask_amount",
            r#"{"label": "Budget", "min": 0, "max": 10, "step": 1, "decimals": 5, "unit": "kg", "unit_position": "after"}"#
        ),
        "ask_amount: decimals must be at most 4"
    );
    assert_eq!(
        reason("ask_map", "{}"),
        "There is no ask widget named \"ask_map\"."
    );
    assert_eq!(
        validate("ask_form", &Value::Null).unwrap_err().reason,
        "ask_form: the input must be an object, not null"
    );
}

#[test]
fn the_form_rules_hold() {
    let field = |rest: &str| {
        format!(
            r#"{{"title": "T", "fields": [{{"name": "a", "label": "A", "kind": "text"}}, {rest}]}}"#
        )
    };
    assert_eq!(
        reason(
            "ask_form",
            &field(r#"{"name": "a", "label": "B", "kind": "note"}"#)
        ),
        "ask_form: fields[1] repeats the name \"a\"."
    );
    assert_eq!(
        reason(
            "ask_form",
            &field(r#"{"name": "b", "label": "B", "kind": "select"}"#)
        ),
        "ask_form: fields[1] is a select and needs options."
    );
    assert_eq!(
        reason(
            "ask_form",
            &field(r#"{"name": "b", "label": "B", "kind": "choice", "options": []}"#)
        ),
        "ask_form: fields[1] is a choice and needs options."
    );
    assert_eq!(
        reason(
            "ask_form",
            &field(r#"{"name": "b", "label": "B", "kind": "checkbox", "options": ["x"]}"#)
        ),
        "ask_form: fields[1] has options but is not a select or a choice."
    );
}

#[test]
fn the_tool_is_a_serial_client_tool_with_no_effects() {
    for s in ASK_SPECS {
        let tool = ask_tool_spec(s);
        assert_eq!(tool.name, s.name);
        assert_eq!(tool.description, s.description);
        assert_eq!(tool.kind, ToolKind::Client);
        assert!(tool.effects.is_empty());
        assert_eq!(tool.concurrency, Concurrency::Serial);
        assert_eq!(tool.scope, None);
        assert_eq!(tool.input_schema, v(s.schema));
    }
}
