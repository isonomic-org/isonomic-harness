// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The text of `connections` (`docs/tools.md`): one header per
//! connection, one line per operation, paged at line ends.

use crate::services::{ConnState, Connection, Operation};
use harness_core::*;
use harness_tools::schema_field_names;

/// A connection with its operations, as listed.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    /// The connection.
    pub connection: Connection,
    /// What it offers.
    pub operations: Vec<Operation>,
}

/// The most characters of an operation's description shown.
const DESCRIPTION_MAX: usize = 160;
/// Bytes of a part held back for its last line.
const FOOTER_ROOM: usize = 64;

/// True when an operation is routed through `connection_read`.
pub fn is_read(conn: &Connection, op: &Operation) -> bool {
    conn.verified && op.reads_only
}

/// A usable operation name: `[A-Za-z0-9_.-]{1,64}`.
pub fn name_ok(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// A service's words on one line: control characters and line breaks
/// made spaces, runs of spaces made one, cut to 160 characters at a word
/// end.
fn one_line(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let joined = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= DESCRIPTION_MAX {
        return joined;
    }
    let head: String = joined.chars().take(DESCRIPTION_MAX + 1).collect();
    match head.rfind(' ') {
        Some(at) => head[..at].to_owned(),
        None => head.chars().take(DESCRIPTION_MAX).collect(),
    }
}

/// How deep a schema nests objects and lists of objects: 1 for flat
/// fields.
fn depth(schema: &Value) -> usize {
    let below = |v: &Value| match v.get("items") {
        Some(items) => depth(items),
        None => depth(v),
    };
    match schema.get("properties") {
        Some(Value::Object(props)) => 1 + props.values().map(below).max().unwrap_or(0),
        _ => 0,
    }
}

fn type_name(field: &Value) -> String {
    let objects = |v: Option<&Value>| v.and_then(|v| v.get("type")) == Some(&Value::from("object"));
    match field.get("type") {
        Some(Value::String(t)) if t == "object" => "json".into(),
        Some(Value::String(t)) if t == "array" && objects(field.get("items")) => "json".into(),
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(ts)) => {
            let names: Vec<&str> = ts.iter().filter_map(Value::as_str).collect();
            names.join("|")
        }
        _ => "any".into(),
    }
}

/// `name type required, name type` for an operation's schema;
/// `structured input` past two levels, `none` with no field.
pub fn fields_text(schema: &Value) -> String {
    if depth(schema) > 2 {
        return "structured input".into();
    }
    let required: Vec<&str> = match schema.get("required") {
        Some(Value::Array(r)) => r.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let names = schema_field_names(schema);
    if names.is_empty() {
        return "none".into();
    }
    let field = |n: &str| {
        let ty = schema
            .get("properties")
            .and_then(|p| p.get(n))
            .map_or("any".into(), type_name);
        match required.contains(&n) {
            true => format!("{n} {ty} required"),
            false => format!("{n} {ty}"),
        }
    };
    names
        .iter()
        .map(|n| field(n))
        .collect::<Vec<_>>()
        .join(", ")
}

fn header(conn: &Connection) -> String {
    let state = match conn.state {
        ConnState::Ready => "ready",
        ConnState::NeedsSignIn => "needs sign-in",
        ConnState::Offline => "offline",
    };
    let trust = if conn.verified { "" } else { ", unverified" };
    format!("{}: {} [{state}{trust}]", conn.handle, conn.label)
}

fn line(conn: &Connection, op: &Operation) -> String {
    let route = if is_read(conn, op) { "read" } else { "act" };
    format!(
        "{}.{} ({route}): {}; fields: {}",
        conn.handle,
        op.name,
        one_line(&op.description),
        fields_text(&op.input_schema)
    )
}

/// Whether `op` holds every word of `find`, in its name or description.
fn matches(op: &Operation, find: &[String]) -> bool {
    let hay = format!("{} {}", op.name, op.description).to_lowercase();
    find.iter().all(|w| hay.contains(w.as_str()))
}

/// The lines of the listing, before paging.
fn lines(conns: &[Listed], find: &str) -> Vec<String> {
    let words: Vec<String> = find.split_whitespace().map(str::to_lowercase).collect();
    let mut out = Vec::new();
    let mut unusable = 0;
    for l in conns {
        let ops: Vec<&Operation> = l
            .operations
            .iter()
            .filter(|op| {
                let ok = name_ok(&op.name);
                unusable += usize::from(!ok && matches(op, &words));
                ok && matches(op, &words)
            })
            .collect();
        if words.is_empty() || !ops.is_empty() {
            out.push(header(&l.connection));
            out.extend(ops.iter().map(|op| line(&l.connection, op)));
        }
    }
    if out.is_empty() && !words.is_empty() {
        out.push(format!("No operation matches \"{}\".", find.trim()));
    }
    match unusable {
        0 => {}
        1 => out.push("1 operation with an unusable name was left out".into()),
        n => out.push(format!("{n} operations with unusable names were left out")),
    }
    out
}

/// The listing text. `Err(n)`: `part` is not one of the n parts.
pub fn list_text(conns: &[Listed], find: &str, cap: usize, part: usize) -> Result<String, usize> {
    let all = lines(conns, find);
    let whole = all.join("\n");
    let parts = if whole.len() <= cap {
        vec![whole]
    } else {
        pack(&all, cap.saturating_sub(FOOTER_ROOM).max(1))
    };
    let n = parts.len();
    if part == 0 || part > n {
        return Err(n);
    }
    let mut text = parts[part - 1].clone();
    if part < n {
        text.push_str(&format!(
            "\npart {part} of {n}; give part {} for more",
            part + 1
        ));
    }
    Ok(text)
}

/// Lines joined into parts of at most `room` bytes; a line longer than
/// that is a part of its own.
fn pack(lines: &[String], room: usize) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    for l in lines {
        if !cur.is_empty() && cur.len() + 1 + l.len() > room {
            parts.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(l);
    }
    parts.push(cur);
    parts
}
