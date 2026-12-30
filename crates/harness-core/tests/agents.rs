// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The agents package's core items: the `delegate_task` spec (AGT-02,
//! AGT-35), its admission, and the `ask_user` spec (AGT-14).

use harness_core::ask::user::ask_user_spec;
use harness_core::kits::agents::AGENTS_SPECS;
use harness_core::offer::{admit, KitCandidate};
use harness_core::{Concurrency, Effect, ScopeKind, ToolSpec, Value};

fn delegate_task() -> ToolSpec {
    AGENTS_SPECS[0].tool_spec()
}

fn property_names(spec: &ToolSpec) -> Vec<String> {
    match spec.input_schema.get("properties") {
        Some(Value::Object(m)) => m.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

// T-AGT-02-1
#[test]
fn delegate_task_spec_is_flat_and_parallel() {
    let spec = delegate_task();
    assert_eq!(spec.name, "delegate_task");
    let props = spec.input_schema.get("properties").unwrap();
    for name in ["task", "title"] {
        let kind = props.get(name).and_then(|p| p.get("type"));
        assert_eq!(kind.and_then(Value::as_str), Some("string"), "{name}");
    }
    assert_eq!(
        spec.input_schema.get("required"),
        Some(&Value::from(vec!["task"]))
    );
    assert_eq!(spec.concurrency, Concurrency::Parallel);
    assert_eq!(
        spec.effects,
        [Effect::ReadsPrivateData, Effect::IngestsUntrustedContent]
    );
    assert_eq!(spec.scope, Some(ScopeKind::Session));
}

// T-AGT-35-1
#[test]
fn delegate_task_has_no_model_parameter() {
    assert_eq!(property_names(&delegate_task()), ["task", "title"]);
}

#[test]
fn delegate_task_is_admitted_without_a_grant() {
    let spec = delegate_task();
    let candidates = [KitCandidate {
        spec: &spec,
        kit: "agents",
        core: true,
    }];
    let kits = ["agents".to_owned()];
    assert_eq!(admit(&kits, &candidates, &[], 4), ["delegate_task"]);
    assert!(
        admit(&[], &candidates, &[], 4).is_empty(),
        "only with the kit"
    );
}

// T-AGT-14-2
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
