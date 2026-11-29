// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Each ask tool's cross-field rules, checked after its schema passed, and
//! the answer envelope.

use crate::display::validate::quote;
use crate::value::Value;
use std::collections::BTreeSet;

/// The field kinds of `ask_form` that take options.
const WITH_OPTIONS: [&str; 2] = ["select", "choice"];

/// The rules of the tool named `name`, or the reason one is broken.
pub(super) fn cross(name: &str, v: &Value) -> Result<(), String> {
    match name {
        "ask_form" => form(v),
        _ => Ok(()),
    }
}

/// `ask_form`: field names are unique; `options` only and always for
/// `select` and `choice`.
fn form(v: &Value) -> Result<(), String> {
    let Some(Value::Array(fields)) = v.get("fields") else {
        return Ok(());
    };
    let mut seen = BTreeSet::new();
    for (i, f) in fields.iter().enumerate() {
        let name = f.get("name").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(name) {
            return Err(format!("fields[{i}] repeats the name {}.", quote(name)));
        }
        let kind = f.get("kind").and_then(Value::as_str).unwrap_or("");
        let options = match f.get("options") {
            Some(Value::Array(o)) => Some(o.len()),
            _ => None,
        };
        match (WITH_OPTIONS.contains(&kind), options) {
            (true, None | Some(0)) => {
                return Err(format!("fields[{i}] is a {kind} and needs options."));
            }
            (false, Some(_)) => {
                return Err(format!(
                    "fields[{i}] has options but is not a select or a choice."
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The answer envelope: `values` with an answer, a `reason` without one.
pub(super) fn envelope(v: &Value) -> Result<(), String> {
    let answered = v.get("answered") == Some(&Value::Bool(true));
    match (
        answered,
        v.get("values").is_some(),
        v.get("reason").is_some(),
    ) {
        (true, true, false) | (false, false, true) => Ok(()),
        (true, false, _) => Err("values is required when answered is true".into()),
        (true, true, true) => Err("reason is not allowed when answered is true".into()),
        (false, true, _) => Err("values is not allowed when answered is false".into()),
        (false, false, false) => Err("reason is required when answered is false".into()),
    }
}
