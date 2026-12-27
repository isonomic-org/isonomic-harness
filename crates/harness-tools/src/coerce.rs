// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Coercion (`docs/tools.md`): unambiguous type mistakes in a call's
//! top-level fields repaired before the guard, by each field's schema
//! `type`. Pure, and doing it twice changes nothing more.

use crate::guard::field_names;
use harness_core::*;

/// The repaired input and the names of the top-level fields it changed,
/// in field order. A field with no schema entry, or a value that could be
/// read more than one way, is left as written.
pub fn coerce(spec: &ToolSpec, input: &Value) -> (Value, Vec<String>) {
    let (Value::Object(fields), Some(Value::Object(props))) =
        (input, spec.input_schema.get("properties"))
    else {
        return (input.clone(), Vec::new());
    };
    let required: Vec<&str> = match spec.input_schema.get("required") {
        Some(Value::Array(r)) => r.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let mut out = fields.clone();
    let mut changed = Vec::new();
    for name in field_names(spec) {
        let (Some(v), Some(schema)) = (fields.get(&name), props.get(&name)) else {
            continue;
        };
        let types = type_names(schema);
        let Some(want) = types
            .first()
            .filter(|_| types.len() == 1 || nullable(&types))
        else {
            continue;
        };
        if matches!(v, Value::Null) {
            // `null` for an optional field whose schema does not allow it.
            if !required.contains(&name.as_str()) && !types.contains(&"null") {
                out.remove(&name);
                changed.push(name);
            }
            continue;
        }
        if let Some(new) = one(want, v) {
            out.insert(name.clone(), new);
            changed.push(name);
        }
    }
    (Value::Object(out), changed)
}

/// The schema's type names, `null` last.
fn type_names(schema: &Value) -> Vec<&str> {
    let mut names: Vec<&str> = match schema.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    names.sort_by_key(|t| *t == "null");
    names
}

/// One type and `null`: coerced as that type.
fn nullable(types: &[&str]) -> bool {
    types.len() == 2 && types[1] == "null"
}

/// `v` as type `want`, when that is unambiguous and differs from `v`.
fn one(want: &str, v: &Value) -> Option<Value> {
    match (want, v) {
        ("integer", Value::String(s)) => integer(s.trim()).map(Value::Number),
        ("integer", Value::Number(Number::Float(f))) => whole(*f).map(Value::Number),
        ("number", Value::String(s)) => match Value::parse_json(s.trim()) {
            Some(n @ Value::Number(_)) => Some(n),
            _ => None,
        },
        ("boolean", Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => None,
        },
        ("array", Value::String(s)) => match Value::parse_json(s.trim()) {
            Some(a @ Value::Array(_)) => Some(a),
            // What looks like a list written as text, a bracket first or
            // lines, is left for the guard to refuse.
            _ if s.trim_start().starts_with('[') || s.contains('\n') => None,
            _ => Some(Value::Array(vec![v.clone()])),
        },
        ("array", Value::Number(_) | Value::Bool(_)) => Some(Value::Array(vec![v.clone()])),
        ("object", Value::String(s)) => match Value::parse_json(s.trim()) {
            Some(o @ Value::Object(_)) => Some(o),
            _ => None,
        },
        ("string", Value::Object(_) | Value::Array(_)) => Some(Value::String(v.to_json())),
        _ => None,
    }
}

/// A whole float as an integer.
fn whole(f: f64) -> Option<Number> {
    if !f.is_finite() || f.fract() != 0.0 || f.abs() >= 9.007_199_254_740_992e15 {
        return None;
    }
    Some(match f < 0.0 {
        true => Number::Signed(f as i64),
        false => Number::Unsigned(f as u64),
    })
}

/// Text that spells an exact integer: digits, or digits with a zero
/// fraction or a non-negative exponent (`2.0`, `1e3`), read from the text
/// with no float step.
fn integer(text: &str) -> Option<Number> {
    let (neg, body) = match text.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (mant, exp) = match body.find(['e', 'E']) {
        Some(i) => (
            &body[..i],
            body[i + 1..].strip_prefix('+').unwrap_or(&body[i + 1..]),
        ),
        None => (body, "0"),
    };
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() || !digits(int) || !digits(frac) || !digits(exp) || exp.is_empty() {
        return None;
    }
    let exp: usize = exp.parse().ok().filter(|e| *e <= 20)?;
    // The digits after the point the exponent does not cover must be zero.
    let (moved, left) = frac.split_at(exp.min(frac.len()));
    if left.bytes().any(|b| b != b'0') {
        return None;
    }
    let all = format!("{int}{moved}{}", "0".repeat(exp - moved.len()));
    let all = all.trim_start_matches('0');
    let all = if all.is_empty() { "0" } else { all };
    match neg {
        false => all.parse::<u64>().ok().map(Number::Unsigned),
        true if all == "0" => Some(Number::Unsigned(0)),
        true => format!("-{all}").parse::<i64>().ok().map(Number::Signed),
    }
}
