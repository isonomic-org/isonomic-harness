// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Each ask tool's rules a schema cannot state, checked after its schema passed, and
//! the answer envelope.

use crate::display::validate::{num, quote};
use crate::value::Value;
use std::collections::BTreeSet;

/// The field kinds of `ask_form` that take options.
const WITH_OPTIONS: [&str; 2] = ["select", "choice"];

/// The rules of the tool named `name`, or the reason one is broken.
pub(super) fn cross(name: &str, v: &Value) -> Result<(), String> {
    match name {
        "ask_form" => form(v),
        "ask_decisions" => decisions(v),
        "ask_period" => period(v),
        "ask_time_slot" => time_slot(v),
        "ask_amount" => amount(v),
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

/// `ask_decisions`: ids are unique, since the answer is keyed by id.
fn decisions(v: &Value) -> Result<(), String> {
    let Some(Value::Array(items)) = v.get("decisions") else {
        return Ok(());
    };
    let mut seen = BTreeSet::new();
    for (i, d) in items.iter().enumerate() {
        let id = d.get("id").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(id) {
            return Err(format!("decisions[{i}] repeats the id {}.", quote(id)));
        }
    }
    Ok(())
}

/// `ask_period`: each date given is a real calendar date, YYYY-MM-DD.
fn period(v: &Value) -> Result<(), String> {
    for key in ["today", "earliest", "latest"] {
        let Some(text) = v.get(key).and_then(Value::as_str) else {
            continue;
        };
        if !is_date(text) {
            let got = quote(text);
            return Err(format!(
                "{key} must be a real date written YYYY-MM-DD, such as 2026-11-29, not {got}."
            ));
        }
    }
    // Both are real dates of one form, so text order is date order.
    let date = |key: &str| v.get(key).and_then(Value::as_str);
    match (date("earliest"), date("latest")) {
        (Some(a), Some(b)) if a > b => Err("earliest must not be after latest.".into()),
        _ => Ok(()),
    }
}

fn number(v: &Value, key: &str) -> Option<f64> {
    match v.get(key) {
        Some(Value::Number(n)) => Some(num(n)),
        _ => None,
    }
}

/// `ask_time_slot`: the hours are in order. `booked_minutes` are minutes
/// after midnight, held to the day (0 to 1439) by the schema.
fn time_slot(v: &Value) -> Result<(), String> {
    match (number(v, "first_hour"), number(v, "last_hour")) {
        (Some(a), Some(b)) if a > b => Err("first_hour must not be after last_hour.".into()),
        _ => Ok(()),
    }
}

/// `ask_amount`: the range is in order and the step goes forward.
fn amount(v: &Value) -> Result<(), String> {
    match (number(v, "min"), number(v, "max")) {
        (Some(a), Some(b)) if a > b => return Err("min must not be above max.".into()),
        _ => {}
    }
    match number(v, "step") {
        Some(step) if step <= 0.0 => Err("step must be above 0.".into()),
        _ => Ok(()),
    }
}

/// The typed fields of the answers that may instead carry `text`, the
/// plain card's answer (`docs/ask.md`).
fn typed(name: &str) -> &'static [&'static str] {
    match name {
        "ask_time_slot" => &["start_minutes"],
        "ask_period" => &["start", "end"],
        "ask_amount" => &["value"],
        _ => &[],
    }
}

/// When answered, the `values` of `ask_time_slot`, `ask_period` and
/// `ask_amount` hold either the typed answer, whole, or `text`: never
/// neither, never both.
pub(super) fn answer(name: &str, v: &Value) -> Result<(), String> {
    let fields = typed(name);
    let Some(values) = v.get("values") else {
        return Ok(());
    };
    if fields.is_empty() {
        return Ok(());
    }
    let has_text = values.get("text").is_some();
    let given = fields.iter().filter(|f| values.get(f).is_some()).count();
    let list = fields.join(" and ");
    match (has_text, given) {
        (true, 0) => Ok(()),
        (true, _) => Err(format!("values holds either {list} or text, not both")),
        (false, 0) => Err(format!("values needs {list}, or text from the plain card")),
        (false, n) if n == fields.len() => Ok(()),
        (false, _) => {
            let missing = fields.iter().find(|f| values.get(f).is_none());
            Err(format!("values.{} is required", missing.unwrap_or(&"")))
        }
    }
}

/// Whether `text` is a calendar date that exists, as `YYYY-MM-DD`.
fn is_date(text: &str) -> bool {
    let b = text.as_bytes();
    let shaped = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
    if !shaped {
        return false;
    }
    let part = |from: usize, to: usize| text[from..to].parse::<u32>().unwrap_or(0);
    let (year, month, day) = (part(0, 4), part(5, 7), part(8, 10));
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    (1..=days).contains(&day)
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
