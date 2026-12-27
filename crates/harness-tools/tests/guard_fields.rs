// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The input guard on field names: an engine tool takes only the fields
//! its schema names; a client tool's schema says whether it is closed.

use harness_core::kits::kit_spec;
use harness_core::*;
use harness_tools::guard;

fn read_file() -> ToolSpec {
    kit_spec("read_file").unwrap().tool_spec()
}

fn parse(text: &str) -> Value {
    Value::parse_json(text).unwrap()
}

fn client(closed: Option<bool>) -> ToolSpec {
    let mut schema = vec![
        ("type", Value::from("object")),
        (
            "properties",
            Value::object([("city", Value::object([("type", Value::from("string"))]))]),
        ),
    ];
    if let Some(c) = closed {
        schema.push(("additionalProperties", Value::Bool(!c)));
    }
    ToolSpec {
        name: "weather".into(),
        description: "The weather.".into(),
        input_schema: Value::object(schema),
        kind: ToolKind::Client,
        effects: Vec::new(),
        concurrency: Concurrency::Parallel,
        scope: None,
    }
}

// T-TLS-06-1
#[test]
fn unknown_field_on_engine_tool_is_refused_with_field_list() {
    let got = guard(&read_file(), &parse(r#"{"path":"a","offset":3}"#), None);
    assert_eq!(
        got.unwrap_err().message,
        "read_file has no field `offset`. Its fields are path, from_line, lines."
    );
    assert!(guard(&read_file(), &parse(r#"{"path":"a","lines":3}"#), None).is_ok());
    // The order of rule 6.1: required and types come first.
    let got = guard(&read_file(), &parse(r#"{"offset":3}"#), None);
    assert_eq!(
        got.unwrap_err().message,
        "read_file needs the field `path`."
    );
    let got = guard(
        &read_file(),
        &parse(r#"{"path":"a","lines":"x","z":1}"#),
        None,
    );
    assert_eq!(
        got.unwrap_err().message,
        "The field `lines` of read_file must be of type integer."
    );
}

// T-TLS-06-2
#[test]
fn open_client_schema_accepts_unknown_field() {
    let input = parse(r#"{"city":"Oslo","units":"metric"}"#);
    assert!(guard(&client(None), &input, None).is_ok());
    assert!(guard(&client(Some(false)), &input, None).is_ok());
}

// T-TLS-06-3
#[test]
fn closed_client_schema_refuses_unknown_field() {
    let input = parse(r#"{"city":"Oslo","units":"metric"}"#);
    let got = guard(&client(Some(true)), &input, None);
    assert_eq!(
        got.unwrap_err().message,
        "weather has no field `units`. Its fields are city."
    );
}

/// A seeded generator, as package 01's.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }
}

fn nested(rng: &mut Rng, depth: usize, budget: &mut usize) -> Value {
    if depth == 0 || *budget == 0 {
        return Value::from("leaf");
    }
    *budget -= 1;
    let n = 1 + rng.below(6) as usize;
    match rng.below(2) {
        0 => Value::Array((0..n).map(|_| nested(rng, depth - 1, budget)).collect()),
        _ => Value::Object(
            (0..n)
                .map(|i| (format!("k{i}"), nested(rng, depth - 1, budget)))
                .collect(),
        ),
    }
}

// T-TLS-06-4
#[test]
fn guard_is_bounded_on_huge_nested_input() {
    let mut deep = ToolSpec {
        name: "deep".into(),
        ..client(Some(true))
    };
    deep.kind = ToolKind::Engine;
    let any = Value::object([(
        "type",
        Value::from(vec![Value::from("object"), Value::from("array")]),
    )]);
    deep.input_schema = Value::object([
        ("type", Value::from("object")),
        ("properties", Value::object([("v", any)])),
    ]);
    let mut rng = Rng(0x5eed);
    for _ in 0..200 {
        let mut budget = 12_000;
        let v = nested(&mut rng, 24, &mut budget);
        let v = match v {
            Value::Object(_) | Value::Array(_) => v,
            other => Value::Array(vec![other]),
        };
        let input = Value::object([("v", v)]);
        let started = std::time::Instant::now();
        let _ = guard(&deep, &input, None);
        assert!(started.elapsed().as_secs() < 2);
        let extra = Value::object([("v", Value::Array(Vec::new())), ("w", Value::Null)]);
        assert!(guard(&deep, &extra, None).is_err(), "an unknown field");
    }
}
