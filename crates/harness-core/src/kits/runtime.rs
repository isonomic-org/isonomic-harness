// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The harness's own tools that are specified like kit tools but have no
//! scope and sit outside the kit count: `find_tool` and `result_read`
//! (`docs/tools.md`). Also the names no client may register and the codes
//! every tool call can answer with.

use super::{field, KitField};
use crate::kinds::{Concurrency, Effect, ToolKind};
use crate::payload::ToolSpec;
use crate::value::Value;

/// A tool of the harness itself, specified like a kit tool but with no
/// scope and outside the kit count.
#[derive(Clone, Debug)]
pub struct PlainSpec {
    /// The name the model calls.
    pub name: &'static str,
    /// One line, at most 140 characters.
    pub description: &'static str,
    /// At most four flat fields.
    pub fields: &'static [KitField],
    /// What a call can do.
    pub effects: &'static [Effect],
    /// How it runs beside other calls.
    pub concurrency: Concurrency,
    /// The schema revision that added it.
    pub since_revision: u32,
}

impl PlainSpec {
    /// The spec as offered: kind engine, `scope: None`.
    pub fn tool_spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.into(),
            description: self.description.into(),
            input_schema: super::flat_schema(self.fields),
            kind: ToolKind::Engine,
            effects: self.effects.to_vec(),
            concurrency: self.concurrency.clone(),
            scope: None,
        }
    }
}

/// `find_tool`: search the left-out tools, or run one of them.
pub const FIND_TOOL: &str = "find_tool";
/// `result_read`: read more of a result that was cut and kept.
pub const RESULT_READ: &str = "result_read";

const READ_IN: &[Effect] = &[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent];

/// `find_tool` and `result_read`, in that order.
pub const RUNTIME_SPECS: &[PlainSpec] = &[
    PlainSpec {
        name: FIND_TOOL,
        description: "Find a tool you lack, or run one you found: give use and input.",
        fields: &[
            field("query", "string", "What you want to do", false),
            field("use", "string", "A tool name from a result", false),
            field("input", "string", "That tool's input, as JSON text", false),
        ],
        effects: &[],
        concurrency: Concurrency::Parallel,
        since_revision: 2,
    },
    PlainSpec {
        name: RESULT_READ,
        description: "Read more of a result that was cut short.",
        fields: &[
            field("call", "string", "The call id named in the cut note", true),
            field("part", "integer", "Part to show, from 1", false),
            field("find", "string", "Only lines containing this", false),
        ],
        effects: READ_IN,
        concurrency: Concurrency::Parallel,
        since_revision: 2,
    },
];

/// A runtime spec by name.
pub fn runtime_spec(name: &str) -> Option<&'static PlainSpec> {
    RUNTIME_SPECS.iter().find(|s| s.name == name)
}

/// Names no client may register, beside every kit spec name.
pub const RESERVED: &[&str] = &[
    FIND_TOOL,
    RESULT_READ,
    "connections",
    "connection_read",
    "connection_act",
    "now",
    "todo",
    "plan",
    "ask_user",
    "find_widget",
    "memory_search",
    "memory_write",
    "memory_forget",
];

/// The model-facing value of an empty input: `{}`.
pub fn empty_input() -> Value {
    Value::object(Vec::<(&str, Value)>::new())
}

/// The codes any tool call can be answered with.
pub mod tool_errors {
    /// The input does not fit the tool.
    pub const INPUT: &str = "tool.input";
    /// No tool has that name.
    pub const UNKNOWN: &str = "tool.unknown";
    /// Past the step's call limit; the runtime's code.
    pub const TOO_MANY: &str = crate::runtime::errors::TOOL_TOO_MANY;
    /// The call passed its deadline.
    pub const TIMEOUT: &str = "tool.timeout";
    /// A kit tool could not work out what it would touch.
    pub const NO_ACCESS: &str = "kit.no_access";
    /// The call's input text was cut off before it ended.
    pub const CUT: &str = "tool.cut";
    /// The tool failed inside.
    pub const PANIC: &str = "tool.panic";
    /// The same call was made too many times in a row.
    pub const REPEAT: &str = "tool.repeat";
    /// Three steps in a row with no valid call.
    pub const BAD_CALLS: &str = "loop.bad_calls";
    /// `find_tool { use }` named no findable tool.
    pub const TOOLS_UNKNOWN: &str = "tools.unknown";
    /// No kept result has that call id.
    pub const RESULT_UNKNOWN: &str = "result.unknown";
    /// The kept result was dropped for the session's size limit.
    pub const RESULT_GONE: &str = "result.gone";
    /// The app gave no answer in time.
    pub const CLIENT_TIMEOUT: &str = "client.timeout";
    /// The app that runs the tool is not connected.
    pub const CLIENT_GONE: &str = "client.gone";
    /// Every code of this module, in file order. `TOO_MANY` is listed by
    /// the runtime's module.
    pub const ALL: &[&str] = &[
        INPUT,
        UNKNOWN,
        TIMEOUT,
        NO_ACCESS,
        CUT,
        PANIC,
        REPEAT,
        BAD_CALLS,
        TOOLS_UNKNOWN,
        RESULT_UNKNOWN,
        RESULT_GONE,
        CLIENT_TIMEOUT,
        CLIENT_GONE,
    ];
}

/// The bytes of a runtime spec in the count of `spec_bytes`; 0 for a name
/// that is not one.
pub fn runtime_spec_bytes(name: &str) -> usize {
    runtime_spec(name).map_or(0, |s| crate::offer::bytes::spec_bytes(&s.tool_spec()))
}
