// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The token estimate: twelfths of a token per character, by class.
//!
//! Every character counts in twelfths of a token by its [`Class`]. A
//! message adds [`MESSAGE_TWELFTHS`], a tool spec [`TOOL_TWELFTHS`], and
//! [`to_tokens`] turns the sum of a whole request into tokens with a 10
//! percent margin, rounding once.

use crate::model::{Message, ModelRequest, Part};
use crate::pictures::IMAGE_PART_TOKENS;
use harness_core::ToolSpec;

/// Twelfths added for every message (4 tokens).
pub const MESSAGE_TWELFTHS: u64 = 48;
/// Twelfths added for every tool spec (8 tokens).
pub const TOOL_TWELFTHS: u64 = 96;
/// Twelfths of a memory reference part (12 tokens, fixed).
pub const MEMORY_REF_TWELFTHS: u64 = 144;
/// Tokens per 1,000 plain characters when nothing was measured.
pub const PLAIN_PER_KCHAR: u32 = 250;
/// The highest measured rate counted, tokens per 1,000 plain characters.
const PLAIN_PER_KCHAR_MAX: u32 = 1_000;

/// How plain characters are counted for one model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rate {
    /// Tokens per 1,000 plain characters, measured by the engine with
    /// the model's tokenizer. `None` means 250. Values under 250 count
    /// as 250 and values over 1,000 as 1,000.
    pub per_kchar: Option<u32>,
}

/// The class of a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// ASCII letters, digits, space, and every control character
    /// (newline and tab included): 3 twelfths, or the measured rate.
    Plain,
    /// 6 twelfths: ASCII punctuation and symbols; U+0080 to U+052F;
    /// U+1E00 to U+1FFF; and every character in no other class.
    Half,
    /// 8 twelfths: U+0590 to U+0DFF, U+FB1D to U+FDFF, U+FE70 to U+FEFF.
    TwoThirds,
    /// 12 twelfths: U+1100 to U+11FF, U+2E80 to U+9FFF, U+A960 to
    /// U+A97F, U+AC00 to U+D7FF, U+F900 to U+FAFF, U+FE30 to U+FE4F,
    /// U+FF00 to U+FFEF, U+1F000 to U+1FAFF, U+20000 to U+3FFFF.
    Whole,
}

impl Class {
    /// Twelfths of one character of this class, plain at 250 a thousand.
    pub fn twelfths(self) -> u64 {
        match self {
            Class::Plain => 3,
            Class::Half => 6,
            Class::TwoThirds => 8,
            Class::Whole => 12,
        }
    }
}

/// The class of `c`. Ranges are tested in the order Plain, Whole,
/// TwoThirds, Half.
pub fn class(c: char) -> Class {
    if c.is_ascii_alphanumeric() || c == ' ' || c.is_control() {
        return Class::Plain;
    }
    let u = c as u32;
    match u {
        0x1100..=0x11FF
        | 0x2E80..=0x9FFF
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7FF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFFEF
        | 0x1F000..=0x1FAFF
        | 0x20000..=0x3FFFF => Class::Whole,
        0x0590..=0x0DFF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF => Class::TwoThirds,
        _ => Class::Half,
    }
}

/// Twelfths of a text: `plain * 3` (or
/// `(plain * rate * 12).div_ceil(1000)` with a measured rate) plus 6,
/// 8 or 12 for each other character. The empty text is 0.
pub fn text_twelfths(text: &str, rate: Rate) -> u64 {
    let (mut plain, mut other) = (0u64, 0u64);
    for c in text.chars() {
        match class(c) {
            Class::Plain => plain += 1,
            k => other += k.twelfths(),
        }
    }
    let plain = match rate.per_kchar {
        None => plain * Class::Plain.twelfths(),
        Some(r) => {
            let r = r.clamp(PLAIN_PER_KCHAR, PLAIN_PER_KCHAR_MAX) as u64;
            (plain * r * 12).div_ceil(1000)
        }
    };
    plain + other
}

/// The canonical JSON text of a value, as `ModelRequest::bytes` writes it.
fn json_twelfths<T: serde::Serialize + ?Sized>(value: &T, rate: Rate) -> u64 {
    let text = serde_json::to_string(value).expect("value serializes");
    text_twelfths(&text, rate)
}

/// Twelfths of one part. Text, context, summary and tool result text
/// count by `text_twelfths`. Structured data and a tool call's input
/// count by their canonical JSON text; a tool call adds its name and
/// call id as text. An attachment or a mention counts the text the
/// request holds for it (its name, media type and text; its target, id
/// and label). A memory reference is `MEMORY_REF_TWELFTHS`; a picture
/// counts its reference (blob id and media type) here, its pixels are
/// the model's to count.
pub fn part_twelfths(part: &Part, rate: Rate) -> u64 {
    let t = |s: &str| text_twelfths(s, rate);
    match part {
        Part::Text { text } | Part::Context { text } | Part::Summary { text } => t(text),
        Part::Attachment {
            name,
            media_type,
            text,
        } => t(name) + t(media_type) + t(text),
        Part::Mention { target, id, label } => t(target) + t(id) + t(label),
        Part::Json { value } => json_twelfths(value, rate),
        Part::MemoryRef { .. } => MEMORY_REF_TWELFTHS,
        Part::ToolCall { call, tool, input } => {
            t(call.as_str()) + t(tool) + json_twelfths(input, rate)
        }
        Part::ToolResult { content, .. } => content.iter().map(|p| part_twelfths(p, rate)).sum(),
        // A picture counts once per request, by `request_twelfths`: which
        // image parts a request keeps depends on its step.
        Part::Image { .. } => 0,
    }
}

/// Twelfths of a message: its parts plus `MESSAGE_TWELFTHS`.
pub fn message_twelfths(message: &Message, rate: Rate) -> u64 {
    let parts: u64 = message.content.iter().map(|p| part_twelfths(p, rate)).sum();
    parts + MESSAGE_TWELFTHS
}

/// Twelfths of a tool spec: its canonical JSON plus `TOOL_TWELFTHS`.
pub fn tool_twelfths(tool: &ToolSpec, rate: Rate) -> u64 {
    json_twelfths(tool, rate) + TOOL_TWELFTHS
}

/// Twelfths of a system text: 0 when empty, else its text plus
/// `MESSAGE_TWELFTHS`.
pub fn system_twelfths(system: &str, rate: Rate) -> u64 {
    match system.is_empty() {
        true => 0,
        false => text_twelfths(system, rate) + MESSAGE_TWELFTHS,
    }
}

/// Twelfths of a whole request: system, tools and messages. Params,
/// the model name, the prefill flag and privacy tags count nothing.
pub fn request_twelfths(request: &ModelRequest, rate: Rate) -> u64 {
    let tools: u64 = request.tools.iter().map(|t| tool_twelfths(t, rate)).sum();
    let messages: u64 = request
        .messages
        .iter()
        .map(|m| message_twelfths(m, rate))
        .sum();
    let images = crate::pictures::count(&request.messages) as u64;
    system_twelfths(&request.system, rate) + tools + messages + images * IMAGE_PART_TOKENS * 12
}

/// Tokens for a sum of twelfths, with the 10 percent margin:
/// `(twelfths * 11).div_ceil(120)`.
pub fn to_tokens(twelfths: u64) -> u64 {
    (twelfths * 11).div_ceil(120)
}

/// The estimate before this one: serialised bytes over four. Kept for
/// tests that compare the two.
pub fn bytes_over_four(request: &ModelRequest) -> u64 {
    (request.bytes().len() as u64).div_ceil(4)
}
