// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The input guard below the top level: nested objects, arrays, enums and
//! the bounds on depth and work.

use harness_core::*;
use harness_tools::*;

fn obj<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::object(pairs)
}

fn ty(t: &str) -> Value {
    obj([("type", t.into())])
}

/// `{options: {mode: "fast"|"slow", depth?: integer}, edits?: [{path, text?}]}`.
fn spec() -> ToolSpec {
    let options = obj([
        ("type", "object".into()),
        ("required", vec!["mode"].into()),
        (
            "properties",
            obj([
                (
                    "mode",
                    obj([
                        ("type", "string".into()),
                        ("enum", vec!["fast", "slow"].into()),
                    ]),
                ),
                ("depth", ty("integer")),
            ]),
        ),
    ]);
    let edit = obj([
        ("type", "object".into()),
        ("required", vec!["path"].into()),
        (
            "properties",
            obj([("path", ty("string")), ("text", ty("string"))]),
        ),
    ]);
    let edits = obj([("type", "array".into()), ("items", edit)]);
    ToolSpec {
        name: "tune".into(),
        description: "Tune.".into(),
        input_schema: obj([
            ("type", "object".into()),
            ("required", vec!["options"].into()),
            ("properties", obj([("options", options), ("edits", edits)])),
        ]),
        kind: ToolKind::Engine,
        effects: vec![],
        concurrency: Concurrency::Parallel,
        scope: None,
    }
}

fn reason(input: Value) -> String {
    guard(&spec(), &input, None).expect_err("refused").message
}

fn edit(path: Value) -> Value {
    obj([("path", path)])
}

fn fast() -> (&'static str, Value) {
    ("options", obj([("mode", "fast".into())]))
}

#[test]
fn nested_input_that_fits_passes() {
    let input = obj([
        (
            "options",
            obj([
                ("mode", "fast".into()),
                ("depth", 3u64.into()),
                ("extra", true.into()),
            ]),
        ),
        (
            "edits",
            Value::Array(vec![edit("a".into()), edit("b".into())]),
        ),
    ]);
    assert_eq!(guard(&spec(), &input, None), Ok(()));
    // A field the schema does not name is the tool's business only when the
    // schema is open: a client tool's is, an engine tool's is not.
    let mut open = input.clone();
    if let Value::Object(m) = &mut open {
        m.insert("other".into(), Value::Null);
    }
    let client = ToolSpec {
        kind: ToolKind::Client,
        ..spec()
    };
    assert_eq!(guard(&client, &open, None), Ok(()));
    assert!(guard(&spec(), &open, None).is_err());
    let no_edits = obj([("options", obj([("mode", "slow".into())]))]);
    assert_eq!(guard(&spec(), &no_edits, None), Ok(()));
}

#[test]
fn nested_failures_name_the_path() {
    let missing = obj([("options", obj([("depth", 1u64.into())]))]);
    assert_eq!(reason(missing), "tune needs the field `options.mode`.");
    let wrong = obj([(
        "options",
        obj([("mode", "fast".into()), ("depth", 1.5.into())]),
    )]);
    assert_eq!(
        reason(wrong),
        "The field `options.depth` of tune must be of type integer."
    );
    let off_list = obj([("options", obj([("mode", "medium".into())]))]);
    assert_eq!(
        reason(off_list),
        "The field `options.mode` of tune must be one of `fast`, `slow`."
    );
    let item = obj([
        fast(),
        (
            "edits",
            Value::Array(vec![edit("a".into()), edit(7u64.into())]),
        ),
    ]);
    assert_eq!(
        reason(item),
        "The field `edits[1].path` of tune must be of type string."
    );
    let item_kind = obj([fast(), ("edits", Value::Array(vec![Value::from("a")]))]);
    assert_eq!(
        reason(item_kind),
        "The field `edits[0]` of tune must be of type object."
    );
    let item_missing = obj([
        fast(),
        ("edits", Value::Array(vec![obj([("text", "x".into())])])),
    ]);
    assert_eq!(
        reason(item_missing),
        "tune needs the field `edits[0].path`."
    );
}

#[test]
fn top_level_reasons_are_unchanged() {
    assert_eq!(reason(obj([])), "tune needs the field `options`.");
    assert_eq!(
        reason(obj([("options", "fast".into())])),
        "The field `options` of tune must be of type object."
    );
}

#[test]
fn enums_compare_numbers_by_value_and_type_lists_allow_any() {
    let mut s = spec();
    s.input_schema = obj([(
        "properties",
        obj([
            (
                "n",
                obj([("enum", Value::Array(vec![15u64.into(), 30u64.into()]))]),
            ),
            ("s", obj([("type", vec!["string", "null"].into())])),
        ]),
    )]);
    let ok = obj([("n", 15.0.into()), ("s", Value::Null)]);
    assert_eq!(guard(&s, &ok, None), Ok(()));
    let bad = guard(&s, &obj([("n", 20u64.into())]), None).unwrap_err();
    assert_eq!(bad.message, "The field `n` of tune must be one of 15, 30.");
    let bad = guard(&s, &obj([("s", 1u64.into())]), None).unwrap_err();
    assert_eq!(
        bad.message,
        "The field `s` of tune must be of type string or null."
    );
}

#[test]
fn schemas_are_read_as_written_so_nullable_is_not_understood() {
    let mut s = spec();
    let nullable = obj([("type", "string".into()), ("nullable", true.into())]);
    let inner = obj([
        ("type", "object".into()),
        ("properties", obj([("t", ty("string"))])),
    ]);
    s.input_schema = obj([("properties", obj([("s", nullable), ("o", inner)]))]);
    // `nullable` is ignored: `null` is not a string, at the top level or
    // nested, though neither field is required.
    let bad = guard(&s, &obj([("s", Value::Null)]), None).unwrap_err();
    assert_eq!(bad.message, "The field `s` of tune must be of type string.");
    let nested = obj([("o", obj([("t", Value::Null)]))]);
    assert!(guard(&s, &nested, None).is_err());
    // Leaving an optional field out passes.
    assert_eq!(guard(&s, &obj([("o", obj([]))]), None), Ok(()));
}

/// A schema `{type: object, properties: {a: ...}}` nested `levels` deep,
/// with `type: string` at the bottom.
fn chain(levels: usize) -> Value {
    let mut s = ty("string");
    for _ in 0..levels {
        s = obj([("type", "object".into()), ("properties", obj([("a", s)]))]);
    }
    s
}

fn chain_input(levels: usize, leaf: Value) -> Value {
    let mut v = leaf;
    for _ in 0..levels {
        v = obj([("a", v)]);
    }
    v
}

#[test]
fn checks_stop_past_the_depth_bound() {
    let mut s = spec();
    s.input_schema = chain(4);
    let bad = guard(&s, &chain_input(4, 1u64.into()), None).unwrap_err();
    assert_eq!(
        bad.message,
        "The field `a.a.a.a` of tune must be of type string."
    );
    // Deeper than the bound, the leaf is left to the tool.
    let deep = DEPTH_MAX + 4;
    s.input_schema = chain(deep);
    assert_eq!(guard(&s, &chain_input(deep, 1u64.into()), None), Ok(()));
    // A shallow mistake in the deep schema is still found.
    let bad = guard(&s, &chain_input(4, 1u64.into()), None).unwrap_err();
    assert_eq!(
        bad.message,
        "The field `a.a.a.a` of tune must be of type object."
    );
}

#[test]
fn checks_stop_past_the_work_bound() {
    let mut items = vec![edit("a".into()); NODES_MAX];
    items.push(edit(1u64.into()));
    let input = obj([fast(), ("edits", Value::Array(items.clone()))]);
    // Past the budget the rest of the input is left to the tool.
    assert_eq!(guard(&spec(), &input, None), Ok(()));
    items.truncate(10);
    items.push(edit(1u64.into()));
    let input = obj([fast(), ("edits", Value::Array(items))]);
    assert!(reason(input).contains("`edits[10].path`"));
}

#[test]
fn a_whole_number_with_a_fraction_is_an_integer() {
    let with = |depth: f64| {
        let options = obj([("mode", "fast".into()), ("depth", Value::from(depth))]);
        obj([("options", options)])
    };
    assert_eq!(guard(&spec(), &with(3.0), None), Ok(()));
    assert!(reason(with(3.5)).contains("`options.depth`"));
}

#[test]
fn top_level_enums_are_checked_whatever_the_nested_work_spent() {
    let spec = ToolSpec {
        name: "pick".into(),
        description: "Pick.".into(),
        input_schema: obj([
            ("type", "object".into()),
            (
                "properties",
                obj([
                    (
                        "a",
                        obj([("type", "array".into()), ("items", ty("string"))]),
                    ),
                    ("mode", obj([("enum", vec!["x"].into())])),
                ]),
            ),
        ]),
        kind: ToolKind::Engine,
        effects: vec![],
        concurrency: Concurrency::Serial,
        scope: None,
    };
    let many = Value::Array(vec![Value::from("s"); NODES_MAX + 10]);
    let input = obj([("a", many), ("mode", "evil".into())]);
    let bad = guard(&spec, &input, None).expect_err("refused");
    assert!(bad.message.contains("`mode`"), "{}", bad.message);
}
