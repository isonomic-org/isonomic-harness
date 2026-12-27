// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Coercion of a call's top-level fields by their schema types.

use harness_core::*;
use harness_tools::coerce;

fn spec() -> ToolSpec {
    let t = |t: &str| Value::object([("type", Value::from(t))]);
    ToolSpec {
        name: "t".into(),
        description: "A table of types.".into(),
        input_schema: Value::object([
            ("type", Value::from("object")),
            ("required", Value::from(vec![Value::from("s")])),
            (
                "properties",
                Value::object([
                    ("i", t("integer")),
                    ("n", t("number")),
                    ("b", t("boolean")),
                    ("a", t("array")),
                    ("o", t("object")),
                    ("s", t("string")),
                ]),
            ),
        ]),
        kind: ToolKind::Engine,
        effects: Vec::new(),
        concurrency: Concurrency::Parallel,
        scope: None,
    }
}

fn run(field: &str, json: &str) -> (Option<Value>, bool) {
    let mut input = Value::parse_json(&format!("{{\"{field}\":{json}}}")).unwrap();
    if field != "s" {
        if let Value::Object(m) = &mut input {
            m.insert("s".into(), Value::from("x"));
        }
    }
    let (out, changed) = coerce(&spec(), &input);
    (out.get(field).cloned(), changed.iter().any(|c| c == field))
}

fn j(text: &str) -> Option<Value> {
    Some(Value::parse_json(text).unwrap())
}

// T-TLS-07-1
#[test]
fn coerce_table() {
    let table: &[(&str, &str, Option<Value>, bool)] = &[
        ("i", r#"" 42 ""#, j("42"), true),
        ("i", r#""2.0""#, j("2"), true),
        ("i", r#""1e3""#, j("1000"), true),
        ("i", "5.0", j("5"), true),
        ("i", "3.5", j("3.5"), false),
        ("i", r#""3.5""#, j(r#""3.5""#), false),
        ("i", r#""null""#, j(r#""null""#), false),
        ("i", "null", None, true),
        ("n", r#""2.5""#, j("2.5"), true),
        ("n", r#""nan""#, j(r#""nan""#), false),
        ("b", r#""TRUE""#, j("true"), true),
        ("b", r#""False""#, j("false"), true),
        ("b", r#""yes""#, j(r#""yes""#), false),
        ("b", "1", j("1"), false),
        ("a", r#""[1,2]""#, j("[1,2]"), true),
        ("a", r#""one""#, j(r#"["one"]"#), true),
        ("a", "7", j("[7]"), true),
        ("a", r#""Smith, John""#, j(r#"["Smith, John"]"#), true),
        ("a", r#""a\nb""#, j(r#""a\nb""#), false),
        ("a", r#""[1, 2""#, j(r#""[1, 2""#), false),
        ("a", r#"" [x""#, j(r#"" [x""#), false),
        ("a", r#""x]""#, j(r#"["x]"]"#), true),
        ("o", r#""{\"k\":1}""#, j(r#"{"k":1}"#), true),
        ("o", r#""[1]""#, j(r#""[1]""#), false),
        ("s", r#"{"k":[1,2]}"#, j(r#""{\"k\":[1,2]}""#), true),
        ("s", "[1]", j(r#""[1]""#), true),
        ("s", "null", j("null"), false),
    ];
    for (field, input, want, changed) in table {
        let got = run(field, input);
        assert_eq!(&got.0, want, "{field} {input}");
        assert_eq!(got.1, *changed, "{field} {input}");
    }
    // Rule 7.8.
    let rf = harness_core::kits::kit_spec("read_file")
        .unwrap()
        .tool_spec();
    let input = Value::parse_json(r#"{"path":"a","from_line":"12","lines":"2.0"}"#).unwrap();
    let (out, changed) = coerce(&rf, &input);
    assert_eq!(out, j(r#"{"path":"a","from_line":12,"lines":2}"#).unwrap());
    assert_eq!(changed, ["from_line", "lines"]);
}

// T-TLS-07-2
#[test]
fn coerce_keeps_large_integers_exact() {
    assert_eq!(run("i", r#""9007199254740993""#).0, j("9007199254740993"));
    assert_eq!(run("i", r#""-9007199254740993""#).0, j("-9007199254740993"));
    assert_eq!(
        run("i", r#""18446744073709551615""#).0,
        j("18446744073709551615")
    );
    assert_eq!(
        run("i", r#""99999999999999999999""#).0,
        j(r#""99999999999999999999""#),
        "past 64 bits it is left"
    );
}

// T-TLS-07-3
#[test]
fn coerce_is_idempotent() {
    let inputs = [
        r#"{"i":"7","n":"1.5","b":"true","a":"x","o":"{}","s":[1]}"#,
        r#"{"i":null,"a":"[1]","s":{"a":"b"}}"#,
        r#"{"i":2.0,"a":3,"s":"plain","z":"9"}"#,
    ];
    for text in inputs {
        let input = Value::parse_json(text).unwrap();
        let (once, _) = coerce(&spec(), &input);
        let (twice, changed) = coerce(&spec(), &once);
        assert_eq!(once, twice, "{text}");
        assert!(changed.is_empty(), "{text}: {changed:?}");
    }
}
