// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading a call's input: only the spec's fields, each of its kind.

use super::super::FsError;
use harness_core::kits::KitSpec;
use harness_core::{Number, Value};

/// A string field, or "" when absent or not a string.
pub(super) fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("")
}

/// A string field also given as a number, as text; "" when absent.
pub(super) fn token(input: &Value, key: &str) -> String {
    match input.get(key) {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(Number::Unsigned(n))) => n.to_string(),
        Some(Value::Number(Number::Signed(n))) => n.to_string(),
        _ => String::new(),
    }
}

/// A boolean field; also `"true"`.
pub(super) fn flag(input: &Value, key: &str) -> bool {
    match input.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s.trim() == "true",
        _ => false,
    }
}

fn input_error(m: impl Into<String>) -> FsError {
    FsError::new("tool.input", m)
}

/// A whole number field, also given as text; `None` when absent.
pub(super) fn whole(input: &Value, key: &str) -> Result<Option<i64>, FsError> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(Number::Unsigned(n))) => Ok(Some(i64::try_from(*n).unwrap_or(i64::MAX))),
        Some(Value::Number(Number::Signed(n))) => Ok(Some(*n)),
        Some(Value::Number(Number::Float(f))) if f.fract() == 0.0 => Ok(Some(*f as i64)),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s.trim().parse().map(Some).map_err(|_| kind(key, "integer")),
        Some(_) => Err(kind(key, "integer")),
    }
}

fn kind(field: &str, kind: &str) -> FsError {
    let word = match kind {
        "integer" => "a whole number",
        "boolean" => "true or false",
        "string" => "a string",
        other => other,
    };
    input_error(format!("{field} is {word}."))
}

/// Every key is a field of the spec, of the field's kind.
pub(super) fn check_fields(spec: &KitSpec, input: &Value) -> Result<(), FsError> {
    let Value::Object(map) = input else {
        return Err(input_error("The input is an object of named fields."));
    };
    for (key, value) in map {
        let Some(field) = spec.fields.iter().find(|f| f.name == key) else {
            let names: Vec<&str> = spec.fields.iter().map(|f| f.name).collect();
            let shown: String = key.chars().take(40).collect();
            return Err(input_error(format!(
                "{shown} is not a field of {}. Its fields are {}.",
                spec.name,
                names.join(", ")
            )));
        };
        let fits = match (field.kind, value) {
            (_, Value::Null) => true,
            ("string", Value::String(_) | Value::Number(_)) => true,
            ("integer", Value::Number(_) | Value::String(_)) => true,
            ("boolean", Value::Bool(_)) => true,
            ("boolean", Value::String(s)) => matches!(s.trim(), "true" | "false"),
            _ => false,
        };
        if !fits {
            return Err(kind(key, field.kind));
        }
    }
    Ok(())
}
