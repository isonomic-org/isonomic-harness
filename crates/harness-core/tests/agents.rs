// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The agents package's core items: the `ask_user` spec (AGT-14).

use harness_core::ask::user::ask_user_spec;
use harness_core::Value;

#[test]
fn ask_user_spec_declares_string_list_options() {
    let schema = ask_user_spec().input_schema;
    let props = schema.get("properties").unwrap();
    let options = props.get("options").unwrap();
    assert_eq!(options.get("type").and_then(Value::as_str), Some("array"));
    assert_eq!(
        options.get("maxItems").map(Value::to_json).as_deref(),
        Some("5")
    );
    let items = options.get("items").unwrap();
    assert_eq!(items.get("type").and_then(Value::as_str), Some("string"));
    assert_eq!(
        items.get("maxLength").map(Value::to_json).as_deref(),
        Some("80")
    );
    let prompt = props.get("prompt").unwrap();
    assert_eq!(
        prompt.get("maxLength").map(Value::to_json).as_deref(),
        Some("500")
    );
    assert_eq!(schema.get("required"), Some(&Value::from(vec!["prompt"])));
}

// T-AGT-16-2
#[test]
fn ask_period_rejects_impossible_dates() {
    use harness_core::ask::validate;
    let leap = Value::parse_json(r#"{"label":"When?","today":"2026-02-29"}"#).unwrap();
    let reason = validate("ask_period", &leap).unwrap_err().reason;
    assert!(reason.contains("today"), "{reason}");
    let backwards = Value::parse_json(
        r#"{"label":"When?","today":"2026-02-28","earliest":"2026-03-02","latest":"2026-03-01"}"#,
    )
    .unwrap();
    let reason = validate("ask_period", &backwards).unwrap_err().reason;
    assert!(
        reason.contains("earliest") && reason.contains("latest"),
        "{reason}"
    );
}
