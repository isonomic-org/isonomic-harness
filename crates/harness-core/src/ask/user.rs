// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `ask_user`: the engine tool that asks the person one question in words,
//! with options when there are clear choices. Its limits live here so the
//! offered schema and the tool's checks cannot drift apart.

use crate::lists::plain_engine;
use crate::ToolSpec;

/// The most characters of a question.
pub const ASK_PROMPT_MAX: usize = 500;
/// The fewest options, when any are given.
pub const ASK_OPTIONS_MIN: usize = 2;
/// The most options.
pub const ASK_OPTIONS_MAX: usize = 5;
/// The most characters of one option.
pub const ASK_OPTION_MAX: usize = 80;
/// Skipped questions in one turn after which no further question is shown.
pub const ASK_SKIPS_MAX: u32 = 2;

const ASK_USER_TEXT: &str = "Ask the person a question, with options when there are clear choices.";
const ASK_USER_SCHEMA: &str = r#"{"type":"object","properties":{"prompt":{"type":"string","maxLength":500},"options":{"type":"array","items":{"type":"string","maxLength":80},"maxItems":5,"description":"2 to 5 choices, best first"},"multiple":{"type":"boolean","description":"Several may be picked"},"free_text":{"type":"boolean"}},"required":["prompt"]}"#;

/// The spec of `ask_user` (kind engine, no effects, serial, no scope).
pub fn ask_user_spec() -> ToolSpec {
    plain_engine("ask_user", ASK_USER_TEXT, ASK_USER_SCHEMA)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offer::bytes::spec_bytes;

    #[test]
    fn the_spec_is_its_planned_size() {
        assert_eq!(spec_bytes(&ask_user_spec()), 397);
    }
}
