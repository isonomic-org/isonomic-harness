// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls written as reply text (`docs/tools.md`): a model that writes a
//! call in its answer instead of making it. Outside Markdown code, a
//! `<tool_call>` or `<function=` block is a call written as text, read in
//! the tagged form (`<function=name><parameter=key>value</parameter>`) or
//! as `{"name": .., "arguments": ..}`; a reply that is nothing but such an
//! object, fenced or not, naming an offered tool, is one too. A block that
//! is not closed runs to the end of the text. Code, fenced or inline, is
//! never read for calls.

mod live;
mod scan;

pub use live::{LiveReply, LiveText};

use super::{parse_input, repair_name, InputText, QUOTED};
use crate::results::head;
use harness_core::*;
use scan::{Found, Scan, FUNCTION, FUNCTION_END};
use std::ops::Range;

const PARAMETER: &str = "<parameter=";
const PARAMETER_END: &str = "</parameter>";

/// The tool name a call is logged under when its name could not be read.
pub const UNNAMED: &str = "tool_call";

/// `meta.repaired` of the result of a call written as reply text.
pub const REPAIRED: &str = "text";

/// A call found in reply text.
#[derive(Clone, Debug, PartialEq)]
pub struct TextCall {
    /// The bytes it takes, with the white space its removal leaves.
    pub span: Range<usize>,
    /// The tool as written, or [`UNNAMED`].
    pub tool: String,
    /// The input as JSON text when it was read, else the text as written.
    pub input: String,
    /// Its name and input were read.
    pub read: bool,
    /// What was written, its first 80 bytes, for an answer that quotes it.
    pub quote: String,
}

/// The calls written in `text`, in order, for a session offering `names`.
pub fn text_calls(text: &str, names: &[String]) -> Vec<TextCall> {
    if let Some(call) = whole_object(text, names) {
        return vec![call];
    }
    let mut scan = Scan::default();
    scan.read(text, true);
    let read = |f: &Found| found(text, f, body_of(&text[f.body.clone()]));
    scan.calls.iter().map(read).collect()
}

/// `text` with the spans of `calls`, found in it, taken out.
pub fn without_calls(text: &str, calls: &[TextCall]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for c in calls {
        out.push_str(&text[at..c.span.start]);
        at = c.span.end;
    }
    out.push_str(&text[at..]);
    out
}

/// A name and input read, or the name when only that could be read.
type Read = Result<(String, Value), Option<String>>;

/// The call the scan found, read as `read`.
fn found(text: &str, f: &Found, read: Read) -> TextCall {
    let written = &text[f.block.clone()];
    let quote = head(written.trim(), QUOTED).to_string();
    let span = f.span.clone();
    match read {
        Ok((tool, input)) => TextCall {
            span,
            tool,
            input: input.to_json(),
            read: true,
            quote,
        },
        Err(name) => TextCall {
            span,
            tool: name.unwrap_or_else(|| UNNAMED.to_string()),
            input: written.to_string(),
            read: false,
            quote,
        },
    }
}

/// The whole text as one call object naming an offered tool.
fn whole_object(text: &str, names: &[String]) -> Option<TextCall> {
    let InputText::Parsed { input, .. } = parse_input(text, false) else {
        return None;
    };
    let Value::Object(fields) = &input else {
        return None;
    };
    let keys = ["name", "arguments", "parameters"];
    if !fields.keys().all(|k| keys.contains(&k.as_str())) {
        return None;
    }
    let name = input.get("name").and_then(Value::as_str)?;
    repair_name(name, names)?;
    let all = 0..text.len();
    let f = Found {
        block: all.clone(),
        body: all.clone(),
        span: all,
    };
    Some(found(text, &f, object(&input)))
}

/// What a call's body says, in either form.
fn body_of(body: &str) -> Read {
    let t = body.trim();
    if t.starts_with(FUNCTION) {
        return tagged(t);
    }
    match parse_input(t, false) {
        InputText::Parsed { input, .. } => object(&input),
        _ => Err(None),
    }
}

/// `{"name": .., "arguments": ..}`, the arguments an object or its text.
fn object(v: &Value) -> Read {
    let name = v.get("name").and_then(Value::as_str).ok_or(None)?;
    let args = v.get("arguments").or_else(|| v.get("parameters"));
    let input = match args {
        None => Value::Object(Default::default()),
        Some(o @ Value::Object(_)) => o.clone(),
        Some(Value::String(s)) => match Value::parse_json(s) {
            Some(o @ Value::Object(_)) => o,
            _ => return Err(Some(name.to_string())),
        },
        Some(_) => return Err(Some(name.to_string())),
    };
    Ok((name.to_string(), input))
}

/// `<function=name><parameter=key>value</parameter>...</function>`. A
/// value that is a JSON object or array is read as one; any other is its
/// text, for coercion to the field's type. Each value ends at the first
/// closing or next opening tag, found in one pass.
fn tagged(t: &str) -> Read {
    let rest = &t[FUNCTION.len()..];
    let close = rest.find('>').ok_or(None)?;
    let name = rest[..close].trim().trim_matches(['"', '\'']);
    if name.is_empty() || name.contains(char::is_whitespace) || name.contains('<') {
        return Err(None);
    }
    let mut body = &rest[close + 1..];
    if let Some(e) = body.find(FUNCTION_END) {
        body = &body[..e];
    }
    let mut fields = Vec::new();
    while let Some(p) = body.find(PARAMETER) {
        let after = &body[p + PARAMETER.len()..];
        let k = after.find('>').ok_or_else(|| Some(name.to_string()))?;
        let key = after[..k].trim().trim_matches(['"', '\'']).to_string();
        let value = &after[k + 1..];
        let end = value
            .match_indices('<')
            .map(|(i, _)| i)
            .find(|&i| value[i..].starts_with(PARAMETER_END) || value[i..].starts_with(PARAMETER))
            .unwrap_or(value.len());
        fields.push((key, field_value(&value[..end])));
        body = value[end..]
            .strip_prefix(PARAMETER_END)
            .unwrap_or(&value[end..]);
    }
    Ok((name.to_string(), Value::object(fields)))
}

/// A parameter's text as a value: one line trimmed, several lines with
/// one line break taken off each end.
fn field_value(raw: &str) -> Value {
    let inner = raw.strip_prefix('\n').unwrap_or(raw);
    let inner = inner.strip_suffix('\n').unwrap_or(inner);
    let text = match inner.trim().contains('\n') {
        true => inner,
        false => inner.trim(),
    };
    match Value::parse_json(text.trim()) {
        Some(v @ (Value::Object(_) | Value::Array(_))) => v,
        _ => Value::String(text.to_string()),
    }
}
