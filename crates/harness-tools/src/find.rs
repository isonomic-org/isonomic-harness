// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `find_tool { query }` (`docs/tools.md`): the tools a session was left
//! without, ranked against a query by BM25 over their names, descriptions
//! and field names, each shown with its fields so it can be run at once.

use crate::guard::field_names;
use crate::results::head;
use harness_core::*;

/// The most hits shown.
const HITS: usize = 5;
/// The most bytes of one hit line.
const HIT_MAX: usize = 400;
/// BM25 constants.
const K1: f64 = 1.5;
const B: f64 = 0.75;

/// The words of a text: lower case, split at every character that is not
/// a letter or digit and at CamelCase steps; a trailing `s` taken off
/// words of 4 letters or more; one-letter words dropped.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_low = false;
    let mut flush = |cur: &mut String| {
        let mut w = std::mem::take(cur);
        if w.chars().count() >= 4 && w.ends_with('s') {
            w.pop();
        }
        if w.chars().count() > 1 {
            out.push(w);
        }
    };
    for c in text.chars() {
        if !c.is_alphanumeric() {
            flush(&mut cur);
            prev_low = false;
            continue;
        }
        if c.is_uppercase() && prev_low {
            flush(&mut cur);
        }
        prev_low = c.is_lowercase() || c.is_numeric();
        cur.extend(c.to_lowercase());
    }
    flush(&mut cur);
    out
}

/// A field's type as a hit shows it.
fn field_type(spec: &ToolSpec, name: &str) -> String {
    let ty = spec
        .input_schema
        .get("properties")
        .and_then(|p| p.get(name))
        .and_then(|f| f.get("type"));
    match ty {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(ts)) => {
            let names: Vec<&str> = ts.iter().filter_map(Value::as_str).collect();
            names.join("|")
        }
        _ => "any".into(),
    }
}

/// One line of a result: `name: description; fields: f1 type required,
/// f2 type` (`fields: none` with no field), cut to 400 bytes.
pub fn render_hit(spec: &ToolSpec) -> String {
    let required: Vec<&str> = match spec.input_schema.get("required") {
        Some(Value::Array(r)) => r.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let fields: Vec<String> = field_names(spec)
        .iter()
        .map(|f| {
            let ty = field_type(spec, f);
            match required.contains(&f.as_str()) {
                true => format!("{f} {ty} required"),
                false => format!("{f} {ty}"),
            }
        })
        .collect();
    let fields = match fields.is_empty() {
        true => "none".to_string(),
        false => fields.join(", "),
    };
    let line = format!("{}: {}; fields: {fields}", spec.name, spec.description);
    head(&line, HIT_MAX).to_string()
}

/// A tool's document: its name words three times, its description words
/// and its field-name words.
fn document(spec: &ToolSpec) -> Vec<String> {
    let name = words(&spec.name);
    let mut doc: Vec<String> = name.iter().chain(&name).chain(&name).cloned().collect();
    doc.extend(words(&spec.description));
    for f in field_names(spec) {
        doc.extend(words(&f));
    }
    doc
}

/// The text of `find_tool { query }` over the left-out specs, given in
/// admission order.
pub fn search(left_out: &[ToolSpec], query: &str) -> String {
    let docs: Vec<Vec<String>> = left_out.iter().map(document).collect();
    let mut q: Vec<String> = Vec::new();
    for w in words(query) {
        if !q.contains(&w) && docs.iter().any(|d| d.contains(&w)) {
            q.push(w);
        }
    }
    let n = docs.len() as f64;
    let avg = docs.iter().map(Vec::len).sum::<usize>() as f64 / n.max(1.0);
    let need = match q.len() >= 4 {
        true => q.len().div_ceil(2),
        false => 1,
    };
    let exact = query.trim();
    let mut hits: Vec<(bool, f64, usize)> = Vec::new();
    for (i, doc) in docs.iter().enumerate() {
        let held = q.iter().filter(|w| doc.contains(w)).count();
        let named = left_out[i].name == exact;
        if held < need.max(1) && !named {
            continue;
        }
        let len = doc.len() as f64;
        let score: f64 = q
            .iter()
            .map(|w| {
                let tf = doc.iter().filter(|d| *d == w).count() as f64;
                let df = docs.iter().filter(|d| d.contains(w)).count() as f64;
                let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
                idf * tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * len / avg.max(1.0)))
            })
            .sum();
        hits.push((named, score, i));
    }
    if hits.is_empty() {
        let all: Vec<&str> = left_out.iter().map(|s| s.name.as_str()).collect();
        return format!("No tool matches. Tools you can find: {}.", all.join(", "));
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
    let mut lines: Vec<String> = hits
        .iter()
        .take(HITS)
        .map(|(_, _, i)| render_hit(&left_out[*i]))
        .collect();
    lines.push("Run one with use and input.".into());
    lines.join("\n")
}
