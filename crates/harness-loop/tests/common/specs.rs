// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Specs with fields, and the runtime's own tools, for tests of the call
//! pipeline.

#![allow(dead_code)]

use harness_core::kits::runtime::runtime_spec;
use harness_core::*;

/// A spec named `name` with fields `(name, type, required)`.
pub fn fields(name: &str, effects: &[Effect], list: &[(&str, &str, bool)]) -> ToolSpec {
    let props = list
        .iter()
        .map(|(n, t, _)| (n.to_string(), Value::object([("type", Value::from(*t))])));
    let required: Vec<Value> = list
        .iter()
        .filter(|f| f.2)
        .map(|f| Value::from(f.0))
        .collect();
    ToolSpec {
        name: name.into(),
        description: format!("The {name} tool."),
        input_schema: Value::object([
            ("type", Value::from("object")),
            ("properties", Value::Object(props.collect())),
            ("required", Value::Array(required)),
        ]),
        kind: ToolKind::Engine,
        effects: effects.to_vec(),
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

pub fn read_file() -> ToolSpec {
    fields(
        "read_file",
        &[Effect::ReadsPrivateData],
        &[
            ("path", "string", true),
            ("from_line", "integer", false),
            ("lines", "integer", false),
        ],
    )
}

pub fn write_file() -> ToolSpec {
    fields(
        "write_file",
        &[Effect::ModifiesData],
        &[
            ("path", "string", true),
            ("text", "string", true),
            ("append", "boolean", false),
        ],
    )
}

pub fn trash_path() -> ToolSpec {
    fields(
        "trash_path",
        &[Effect::ModifiesData],
        &[("path", "string", true)],
    )
}

/// `find_tool` as the offer adds it.
pub fn find_tool() -> ToolSpec {
    runtime_spec("find_tool")
        .expect("a runtime tool")
        .tool_spec()
}
