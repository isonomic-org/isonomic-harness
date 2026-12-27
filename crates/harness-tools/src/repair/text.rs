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

use super::{parse_input, repair_name, InputText, QUOTED};
use crate::results::head;
use harness_core::*;
use std::ops::Range;

const OPEN: &str = "<tool_call>";
const CLOSE: &str = "</tool_call>";
const FUNCTION: &str = "<function=";
const FUNCTION_END: &str = "</function>";
const PARAMETER: &str = "<parameter=";
const PARAMETER_END: &str = "</parameter>";

/// The tool name a call is logged under when its name could not be read.
pub const UNNAMED: &str = "tool_call";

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
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = next_marker(text, at) {
        let (end, read) = block(text, start);
        out.push(found(text, start..end, read));
        at = end;
    }
    out
}

/// How much of `text`, still streaming, may be shown: none while it could
/// be one call object, else up to the first call or a trailing part of a
/// tag that could start one.
pub fn live_end(text: &str) -> usize {
    if could_be_object(text) {
        return 0;
    }
    let marker = next_marker(text, 0).unwrap_or(text.len());
    let tail = text.rfind('<').filter(|&i| {
        let r = &text[i..];
        OPEN.starts_with(r) || FUNCTION.starts_with(r)
    });
    marker.min(tail.unwrap_or(text.len()))
}

/// A name and input read, or the name when only that could be read.
type Read = Result<(String, Value), Option<String>>;

/// A call taking `span` of `text`, widened over the white space it leaves.
fn found(text: &str, span: Range<usize>, read: Read) -> TextCall {
    let written = &text[span.clone()];
    let after = text[span.end..].len() - text[span.end..].trim_start().len();
    let mut span = span.start..span.end + after;
    if span.end == text.len() {
        span.start = text[..span.start].trim_end().len();
    }
    let quote = head(written.trim(), QUOTED).to_string();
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
    Some(found(text, 0..text.len(), object(&input)))
}

/// Where the next call starts at or after `from`, skipping code.
fn next_marker(text: &str, from: usize) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = from;
    while i < b.len() {
        if i == 0 || b[i - 1] == b'\n' {
            let indent = text[i..].len() - text[i..].trim_start_matches(' ').len();
            if indent <= 3 && text[i + indent..].starts_with("```") {
                i = fence_end(text, i + indent);
                continue;
            }
        }
        match b[i] {
            b'`' => {
                let run = text[i..].len() - text[i..].trim_start_matches('`').len();
                i = match find_run(text, i + run, run) {
                    Some(close) => close + run,
                    None => i + run,
                };
            }
            b'<' if text[i..].starts_with(OPEN) || text[i..].starts_with(FUNCTION) => {
                return Some(i)
            }
            _ => i += 1,
        }
    }
    None
}

/// Past the line that closes the fence opening at `at`, or the end.
fn fence_end(text: &str, at: usize) -> usize {
    let mut line = match text[at..].find('\n') {
        Some(n) => at + n + 1,
        None => return text.len(),
    };
    while line < text.len() {
        let next = text[line..].find('\n').map_or(text.len(), |n| line + n + 1);
        let l = text[line..next].trim();
        if l.starts_with("```") && l.trim_start_matches('`').is_empty() {
            return next;
        }
        line = next;
    }
    text.len()
}

/// Where a run of exactly `n` backticks starts at or after `from`.
fn find_run(text: &str, from: usize, n: usize) -> Option<usize> {
    let mut i = from;
    while let Some(k) = text[i..].find('`').map(|k| i + k) {
        let run = text[k..].len() - text[k..].trim_start_matches('`').len();
        if run == n {
            return Some(k);
        }
        i = k + run;
    }
    None
}

/// The end of the call starting at `start`, and what it says.
fn block(text: &str, start: usize) -> (usize, Read) {
    let rest = &text[start..];
    if let Some(body) = rest.strip_prefix(OPEN) {
        return match body.find(CLOSE) {
            Some(c) => (start + OPEN.len() + c + CLOSE.len(), body_of(&body[..c])),
            None => (text.len(), body_of(body)),
        };
    }
    let end = rest
        .find(FUNCTION_END)
        .map_or(text.len(), |e| start + e + FUNCTION_END.len());
    let read = body_of(&text[start..end]);
    // A closing tag of a wrapper that was never opened goes with it.
    let after = text[end..].trim_start();
    match after.strip_prefix(CLOSE) {
        Some(left) => (text.len() - left.len(), read),
        None => (end, read),
    }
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
/// text, for coercion to the field's type.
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
        let end = [value.find(PARAMETER_END), value.find(PARAMETER)]
            .into_iter()
            .flatten()
            .min()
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

/// Whether `text` so far could still be a reply that is one call object.
fn could_be_object(text: &str) -> bool {
    let mut t = text.trim_start();
    if let Some(rest) = t.strip_prefix("```") {
        let alnum = |s: &str| s.trim().chars().all(|c| c.is_ascii_alphanumeric());
        match rest.split_once('\n') {
            None => return alnum(rest),
            Some((lang, body)) if alnum(lang) => t = body.trim_start(),
            Some(_) => return false,
        }
    } else if "```".starts_with(t) {
        return true;
    }
    let Some(rest) = t.strip_prefix('{') else {
        return t.is_empty();
    };
    let rest = rest.trim_start();
    let key = "\"name\"";
    key.starts_with(rest) || rest.starts_with(key)
}
