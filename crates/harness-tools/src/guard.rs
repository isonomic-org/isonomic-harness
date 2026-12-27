// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Input guards: a call whose input does not fit its tool never runs; the
//! model gets a readable reason instead.
//!
//! The schema subset checked: `type` (a name or a list of names),
//! `properties`, `required`, `items` (one schema for every item) and
//! `enum`, at the top level and in nested objects and arrays, and
//! `additionalProperties` at the top level (an engine tool takes no field
//! its schema does not name). Anything
//! else in a schema is left to the tool. A reason names the field by its
//! path, such as `options.mode` or `edits[2].path`.
//!
//! A schema is checked as written, a client tool's too: a `nullable`
//! keyword is not understood (write a type list such as
//! `["string", "null"]`), and `null` for an optional field, top level or
//! nested, is refused unless its schema allows `"null"`.

use harness_core::*;

/// Nested objects and arrays are checked this many levels below the top;
/// deeper values are left to the tool.
pub const DEPTH_MAX: usize = 16;

/// At most this many values of one input are checked against a nested
/// schema; past it the rest is left to the tool, so a huge input costs a
/// bounded amount of work. The top-level fields are always checked.
pub const NODES_MAX: usize = 10_000;

/// At most this many allowed values are named in a reason.
const ENUM_NAMED: usize = 10;

/// Why a call's input was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardFailure {
    /// A sentence the model can act on.
    pub message: String,
}

/// Check a call's input against its tool's schema: the input parsed, it is
/// an object, required fields are present and types match, at the top
/// level first and then in nested objects and arrays.
pub fn guard(spec: &ToolSpec, input: &Value, input_raw: Option<&str>) -> Result<(), GuardFailure> {
    let fail = |message: String| Err(GuardFailure { message });
    if let Some(raw) = input_raw {
        return fail(format!(
            "The input to {} was not valid JSON: {}",
            spec.name,
            shorten(raw)
        ));
    }
    let schema = &spec.input_schema;
    let Value::Object(fields) = input else {
        return fail(format!("The input to {} must be a JSON object.", spec.name));
    };
    if let Some(Value::Array(required)) = schema.get("required") {
        for name in required.iter().filter_map(Value::as_str) {
            if !fields.contains_key(name) {
                return fail(format!("{} needs the field `{name}`.", spec.name));
            }
        }
    }
    let Some(Value::Object(props)) = schema.get("properties") else {
        return Ok(());
    };
    for (name, value) in fields {
        let Some(want) = props
            .get(name)
            .and_then(|p| p.get("type"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        if !has_type(value, want) {
            return fail(format!(
                "The field `{name}` of {} must be of type {want}.",
                spec.name
            ));
        }
    }
    // Every top-level field's enum and types first, whatever the budget
    // the nested walk then spends.
    for (name, value) in fields {
        if let Some(sub) = props.get(name) {
            fits(sub, value, name, &spec.name).map_err(|message| GuardFailure { message })?;
        }
    }
    unknown(spec, fields, props).map_err(|message| GuardFailure { message })?;
    let mut walk = Walk {
        tool: &spec.name,
        budget: NODES_MAX,
    };
    for (name, value) in fields {
        if let Some(sub) = props.get(name) {
            walk.check(sub, value, name, 1)
                .map_err(|message| GuardFailure { message })?;
        }
    }
    Ok(())
}

/// The top-level field names of a spec: the required ones in their order,
/// then the rest by name (the schema keeps no other order).
pub fn field_names(spec: &ToolSpec) -> Vec<String> {
    schema_field_names(&spec.input_schema)
}

/// The top-level field names of an input schema, as [`field_names`].
pub fn schema_field_names(schema: &Value) -> Vec<String> {
    let mut known: Vec<String> = match schema.get("required") {
        Some(Value::Array(r)) => r
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    };
    if let Some(Value::Object(props)) = schema.get("properties") {
        for k in props.keys() {
            if !known.contains(k) {
                known.push(k.clone());
            }
        }
    }
    known
}

/// `failure` with ` Its fields are a, b, c.` added, unless it says so
/// already.
pub fn with_fields(failure: GuardFailure, spec: &ToolSpec) -> GuardFailure {
    let names = field_names(spec);
    if names.is_empty() || failure.message.contains("Its fields are") {
        return failure;
    }
    GuardFailure {
        message: format!("{} Its fields are {}.", failure.message, names.join(", ")),
    }
}

/// An unknown top-level field: refused for an engine tool unless its schema
/// says `additionalProperties: true`, and for a client tool only when its
/// schema says `additionalProperties: false`.
fn unknown(spec: &ToolSpec, fields: &Obj, props: &Obj) -> Result<(), String> {
    let open = match spec.input_schema.get("additionalProperties") {
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(_)) => true,
        _ => spec.kind == ToolKind::Client,
    };
    let Some(name) = fields.keys().find(|k| !open && !props.contains_key(*k)) else {
        return Ok(());
    };
    let (name, tool) = (shorten(name), &spec.name);
    let known = field_names(spec);
    Err(match known.is_empty() {
        true => format!("{tool} has no field `{name}`. It takes no fields."),
        false => format!(
            "{tool} has no field `{name}`. Its fields are {}.",
            known.join(", ")
        ),
    })
}

type Obj = std::collections::BTreeMap<String, Value>;

/// One input's nested check, with what is left of its work budget.
struct Walk<'a> {
    tool: &'a str,
    budget: usize,
}

impl Walk<'_> {
    /// Check `v` at `path`, `depth` levels below the top, against `schema`.
    fn check(&mut self, schema: &Value, v: &Value, path: &str, depth: usize) -> Result<(), String> {
        if self.budget == 0 {
            return Ok(());
        }
        self.budget -= 1;
        let tool = self.tool;
        fits(schema, v, path, tool)?;
        if depth >= DEPTH_MAX {
            return Ok(());
        }
        match v {
            Value::Object(fields) => {
                if let Some(Value::Array(required)) = schema.get("required") {
                    for name in required.iter().filter_map(Value::as_str) {
                        if !fields.contains_key(name) {
                            return Err(format!("{tool} needs the field `{path}.{name}`."));
                        }
                    }
                }
                if let Some(Value::Object(props)) = schema.get("properties") {
                    for (name, value) in fields {
                        if let Some(sub) = props.get(name) {
                            self.check(sub, value, &format!("{path}.{name}"), depth + 1)?;
                        }
                    }
                }
            }
            Value::Array(items) => {
                if let Some(sub @ Value::Object(_)) = schema.get("items") {
                    for (i, item) in items.iter().enumerate() {
                        self.check(sub, item, &format!("{path}[{i}]"), depth + 1)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Whether `v` at `path` is one of the schema's `enum` values and of one
/// of its types, where it names them.
fn fits(schema: &Value, v: &Value, path: &str, tool: &str) -> Result<(), String> {
    if let Some(Value::Array(allowed)) = schema.get("enum") {
        if !allowed.iter().any(|a| same(a, v)) {
            return Err(format!(
                "The field `{path}` of {tool} must be one of {}.",
                named(allowed)
            ));
        }
    }
    if let Some(want) = types(schema) {
        if !want.iter().any(|t| has_type(v, t)) {
            let want = want.join(" or ");
            return Err(format!(
                "The field `{path}` of {tool} must be of type {want}."
            ));
        }
    }
    Ok(())
}

/// The type names a schema allows, if it names any.
fn types(schema: &Value) -> Option<Vec<&str>> {
    match schema.get("type") {
        Some(Value::String(t)) => Some(vec![t.as_str()]),
        Some(Value::Array(ts)) => {
            let names: Vec<&str> = ts.iter().filter_map(Value::as_str).collect();
            (!names.is_empty()).then_some(names)
        }
        _ => None,
    }
}

fn has_type(v: &Value, t: &str) -> bool {
    match (t, v) {
        ("string", Value::String(_))
        | ("boolean", Value::Bool(_))
        | ("array", Value::Array(_))
        | ("object", Value::Object(_))
        | ("null", Value::Null)
        | ("number", Value::Number(_)) => true,
        // A whole number written with a fraction (`3.0`) is an integer.
        ("integer", Value::Number(n)) => match n {
            Number::Float(f) => f.fract() == 0.0 && f.is_finite(),
            _ => true,
        },
        _ => false,
    }
}

fn num(n: &Number) -> f64 {
    match *n {
        Number::Unsigned(u) => u as f64,
        Number::Signed(i) => i as f64,
        Number::Float(f) => f,
    }
}

/// Whether `v` is the enum value `allowed`; numbers compare by value.
fn same(allowed: &Value, v: &Value) -> bool {
    match (allowed, v) {
        (Value::Number(a), Value::Number(b)) => num(a) == num(b),
        _ => allowed == v,
    }
}

/// The allowed values as a reason names them, the first few only.
fn named(allowed: &[Value]) -> String {
    let mut words: Vec<String> = allowed
        .iter()
        .take(ENUM_NAMED)
        .map(|a| match a {
            Value::String(s) => format!("`{}`", shorten(s)),
            Value::Number(n) => format!("{}", num(n)),
            Value::Bool(b) => b.to_string(),
            Value::Null => "null".into(),
            _ => "a listed value".into(),
        })
        .collect();
    if allowed.len() > ENUM_NAMED {
        words.push("...".into());
    }
    words.join(", ")
}

fn shorten(raw: &str) -> String {
    crate::results::head(raw, 80).to_owned()
}
