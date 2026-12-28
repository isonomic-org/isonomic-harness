// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an approval shows of an operation's input (`docs/kits-documents.md`
//! section on connections): who it goes to first, then every other field,
//! nothing cut. A value keeps its object keys in name order, so "schema
//! order" is the order of the schema's property names.

use crate::value::Value;

/// Field names that say where something goes.
const RECIPIENTS: &[&str] = &[
    "to",
    "cc",
    "bcc",
    "recipient",
    "recipients",
    "channel",
    "chat",
    "phone",
    "email",
    "address",
];

/// Whether a field names a recipient.
fn recipient(name: &str) -> bool {
    RECIPIENTS.contains(&name)
        || ["_to", "_recipient", "_recipients"]
            .iter()
            .any(|end| name.ends_with(end))
}

/// A value as the person reads it: text as it is, lists joined by `, `,
/// objects as compact JSON.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(shown).collect::<Vec<_>>().join(", "),
        other => other.to_json(),
    }
}

/// The lines an approval shows for an operation's input: recipients first
/// under `Goes to`, each indented by two spaces; then every other field
/// as `name: value`, the schema's fields before any it does not name.
/// Nothing is cut.
pub fn render_input(schema: &Value, input: &Value) -> Vec<String> {
    let Value::Object(given) = input else {
        return Vec::new();
    };
    let mut names: Vec<&str> = match schema.get("properties") {
        Some(Value::Object(props)) => props.keys().map(String::as_str).collect(),
        _ => Vec::new(),
    };
    names.retain(|n| given.contains_key(*n));
    names.extend(
        given
            .keys()
            .map(String::as_str)
            .filter(|k| !names.contains(k))
            .collect::<Vec<_>>(),
    );
    let line = |n: &str| format!("{n}: {}", shown(&given[n]));
    let (to, rest): (Vec<&str>, Vec<&str>) = names.into_iter().partition(|n| recipient(n));
    let mut out = Vec::new();
    if !to.is_empty() {
        out.push("Goes to".to_owned());
        out.extend(to.iter().map(|n| format!("  {}", line(n))));
    }
    out.extend(rest.iter().map(|n| line(n)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(names: &[&str]) -> Value {
        let p = names
            .iter()
            .map(|n| (*n, Value::object([("type", Value::from("string"))])));
        Value::object([("properties", Value::object(p))])
    }

    // T-KIT-22-1, in the name order a value keeps.
    #[test]
    fn recipients_are_listed_first() {
        let schema = props(&["subject", "body", "to"]);
        let input = Value::object([
            ("subject", Value::from("Hi")),
            ("body", Value::from("Text")),
            ("to", Value::from("a@example.com")),
        ]);
        let lines = render_input(&schema, &input);
        assert_eq!(
            lines,
            [
                "Goes to",
                "  to: a@example.com",
                "body: Text",
                "subject: Hi"
            ]
        );
    }

    #[test]
    fn lists_join_objects_stay_json_and_nothing_is_cut() {
        let schema = props(&["cc", "reply_to", "meta"]);
        let long = "x".repeat(2_500);
        let input = Value::object([
            ("cc", Value::from(vec!["a@x", "b@x"])),
            ("reply_to", Value::from("c@x")),
            ("meta", Value::object([("k", Value::from(1_u64))])),
            ("note", Value::from(long.as_str())),
        ]);
        let lines = render_input(&schema, &input);
        assert_eq!(
            lines[..4],
            [
                "Goes to",
                "  cc: a@x, b@x",
                "  reply_to: c@x",
                r#"meta: {"k":1}"#
            ]
        );
        assert_eq!(lines[4], format!("note: {long}"));
    }
}
