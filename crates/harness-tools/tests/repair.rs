// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tool names spelled another way, and input texts read with care.

use harness_core::*;
use harness_tools::*;

fn names() -> Vec<String> {
    ["read_file", "write_file", "run_command"]
        .map(String::from)
        .to_vec()
}

// T-TLS-08-1
#[test]
fn repair_name_table() {
    let names = names();
    let written = [
        "ReadFile",
        "read-file",
        "read file",
        "READ_FILE",
        "read_file_tool",
        "ReadFileTool_tool",
    ];
    for w in written {
        assert_eq!(repair_name(w, &names), Some("read_file"), "{w}");
    }
    assert_eq!(repair_name("write_files", &names), None);
    let quoted = "run_command\" parameter=\"x";
    assert_eq!(repair_name(quoted, &names), Some("run_command"));
}

#[test]
fn hint_names_near_tools_nearest_first() {
    let names = names();
    assert_eq!(hint("write_files", &names), ["write_file"]);
    assert_eq!(hint("file_read", &names).len(), 2);
    assert!(hint("zebra", &names).is_empty());
}

// T-TLS-09-1
#[test]
fn empty_input_text_is_an_empty_object() {
    let read = parse_input("   ", false);
    assert_eq!(read, InputText::Empty);
    let input = read.input().expect("an input");
    assert_eq!(input, Value::Object(Default::default()));
    let spec = ToolSpec {
        name: "list_dir".into(),
        description: "List.".into(),
        input_schema: Value::object([
            ("type", Value::from("object")),
            (
                "properties",
                Value::object([("path", Value::object([("type", Value::from("string"))]))]),
            ),
        ]),
        kind: ToolKind::Engine,
        effects: vec![],
        concurrency: Concurrency::Parallel,
        scope: None,
    };
    assert_eq!(guard(&spec, &input, None), Ok(()));
}

// T-TLS-09-3
#[test]
fn fence_and_trailing_comma_are_the_only_repairs() {
    let want = Value::object([("path", Value::from("a"))]);
    for (text, how) in [
        ("```json\n{\"path\":\"a\"}\n```", "fence"),
        ("{\"path\":\"a\",}", "comma"),
    ] {
        let read = parse_input(text, false);
        assert_eq!(
            read,
            InputText::Parsed {
                input: want.clone(),
                repaired: Some(how)
            },
            "{text}"
        );
    }
    assert_eq!(
        parse_input("{'path':'a'}", false),
        InputText::Bad("{'path':'a'}".into())
    );
    assert_eq!(parse_input("{\"path\":\"a\"}", false).input(), Some(want));
}

#[test]
fn text_that_ends_early_is_cut_off() {
    let text = "{\"path\":\"Design/a.md\",\"text\":\"hello";
    assert_eq!(parse_input(text, false), InputText::Cut);
    assert_eq!(parse_input("{\"a\":1} x}", true), InputText::Cut);
    let long = format!("{{{}}}", "é".repeat(100));
    match parse_input(&long, false) {
        InputText::Bad(q) => assert!(q.len() <= 80 && long.starts_with(&q)),
        other => panic!("{other:?}"),
    }
}
