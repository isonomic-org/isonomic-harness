// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `find_tool { query }`: ranking and the lines it prints.

use harness_core::*;
use harness_tools::find::{search, words};

fn spec(name: &str, description: &str, fields: &[(&str, &str, bool)]) -> ToolSpec {
    let props = fields
        .iter()
        .map(|(n, t, _)| (n.to_string(), Value::object([("type", Value::from(*t))])));
    let required: Vec<Value> = fields
        .iter()
        .filter(|f| f.2)
        .map(|f| Value::from(f.0))
        .collect();
    ToolSpec {
        name: name.into(),
        description: description.into(),
        input_schema: Value::object([
            ("type", Value::from("object")),
            ("properties", Value::Object(props.collect())),
            ("required", Value::Array(required)),
        ]),
        kind: ToolKind::Engine,
        effects: vec![],
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

fn left_out() -> Vec<ToolSpec> {
    vec![
        spec(
            "write_file",
            "Create or replace a text file with the whole text, or add text to its end.",
            &[
                ("path", "string", true),
                ("text", "string", true),
                ("append", "boolean", false),
            ],
        ),
        spec(
            "edit_file",
            "Replace one place in a text file. find must match exactly one place; give more lines if it matches more.",
            &[
                ("path", "string", true),
                ("find", "string", true),
                ("replace", "string", true),
            ],
        ),
        spec("trash_path", "Move a file or folder to the trash.", &[("path", "string", true)]),
    ]
}

// T-TLS-17-1
#[test]
fn find_ranks_name_hits_first_and_prints_fields() {
    let text = search(&left_out()[..2], "write a file");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "write_file: Create or replace a text file with the whole text, or add text to its end.; \
         fields: path string required, text string required, append boolean"
    );
    assert!(lines[1].starts_with("edit_file: "), "{text}");
    assert_eq!(lines.last(), Some(&"Run one with use and input."));
    let named = search(&left_out(), "trash_path");
    assert!(named.starts_with("trash_path: "), "{named}");
}

// T-TLS-17-2
#[test]
fn find_with_no_hit_lists_all_names() {
    assert_eq!(
        search(&left_out(), "zebra"),
        "No tool matches. Tools you can find: write_file, edit_file, trash_path."
    );
}

#[test]
fn words_split_case_and_drop_plurals() {
    assert_eq!(
        words("ReadFiles a b2 of-it"),
        ["read", "file", "b2", "of", "it"]
    );
}
