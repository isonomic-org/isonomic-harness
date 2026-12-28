// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls written as reply text: found, read in either form, and never
//! found in code.

use harness_core::*;
use harness_tools::repair::UNNAMED;
use harness_tools::*;

fn names() -> Vec<String> {
    ["react", "read_file"].map(String::from).to_vec()
}

fn one(text: &str) -> TextCall {
    let found = text_calls(text, &names());
    assert_eq!(found.len(), 1, "{text}: {found:?}");
    found.into_iter().next().unwrap()
}

fn input(c: &TextCall) -> Value {
    Value::parse_json(&c.input).expect("read input")
}

#[test]
fn the_tagged_form_as_a_small_model_writes_it() {
    let text =
        "<tool_call> <function=react> <parameter=emoji> 👍 </parameter> </function> </tool_call>";
    let c = one(text);
    assert!(c.read);
    assert_eq!(c.tool, "react");
    assert_eq!(input(&c), Value::object([("emoji", Value::from("👍"))]));
    assert_eq!(c.span, 0..text.len());
}

#[test]
fn prose_around_a_call_stays_and_the_call_leaves_no_gap() {
    let text = "Glad to help!\n\n<tool_call>\n<function=react>\n<parameter=emoji>\n🙏\n</parameter>\n</function>\n</tool_call>\n";
    let c = one(text);
    assert_eq!(&text[..c.span.start], "Glad to help!");
    assert_eq!(c.span.end, text.len());
    let mid = "Before <tool_call><function=react></function></tool_call>  after";
    let c = one(mid);
    assert_eq!(
        format!("{}{}", &mid[..c.span.start], &mid[c.span.end..]),
        "Before after"
    );
    assert_eq!(input(&c), Value::object::<&str>([]));
}

#[test]
fn several_parameters_lines_and_json_values() {
    let text = "<function=read_file>\n<parameter=path>\nnotes.md\n</parameter>\n<parameter=lines>[1, 2]</parameter>\n<parameter=body>\nline one\nline two\n</parameter>\n</function>";
    let c = one(text);
    let want = Value::object([
        ("path", Value::from("notes.md")),
        ("lines", Value::parse_json("[1,2]").unwrap()),
        ("body", Value::from("line one\nline two")),
    ]);
    assert_eq!(input(&c), want);
}

#[test]
fn the_json_form_in_tags_with_arguments_as_an_object_or_as_text() {
    let a = one(r#"<tool_call>{"name": "react", "arguments": {"emoji": "👍"}}</tool_call>"#);
    let b = one(r#"<tool_call>{"name":"react","arguments":"{\"emoji\":\"👍\"}"}</tool_call>"#);
    assert_eq!((a.read, b.read), (true, true));
    assert_eq!(input(&a), input(&b));
    let fenced = one("<tool_call>\n```json\n{\"name\": \"react\", \"parameters\": {\"emoji\": \"x\"}}\n```\n</tool_call>");
    assert_eq!(input(&fenced), Value::object([("emoji", Value::from("x"))]));
}

#[test]
fn a_reply_that_is_only_a_call_object_naming_an_offered_tool() {
    let fenced = "```json\n{\"name\": \"react\", \"arguments\": {\"emoji\": \"👍\"}}\n```";
    assert_eq!(one(fenced).tool, "react");
    assert_eq!(one(r#" {"name": "react"} "#).tool, "react");
    // Not offered, other keys, or more than the object: an answer.
    for text in [
        r#"{"name": "dance", "arguments": {}}"#,
        r#"{"name": "react", "age": 3}"#,
        "Like this:\n```json\n{\"name\": \"react\", \"arguments\": {}}\n```",
    ] {
        assert!(text_calls(text, &names()).is_empty(), "{text}");
    }
}

#[test]
fn an_unclosed_call_runs_to_the_end_and_is_read_as_far_as_it_goes() {
    let c = one("Sure.\n<tool_call>\n<function=react>\n<parameter=emoji>\n👍");
    assert!(c.read);
    assert_eq!(input(&c), Value::object([("emoji", Value::from("👍"))]));
    assert_eq!(c.span.start, "Sure.".len());
}

#[test]
fn a_call_that_cannot_be_read_is_found_and_quoted() {
    for text in [
        "<tool_call> <function=rea",
        "<tool_call>react with a thumb</tool_call>",
        "<tool_call>",
    ] {
        let c = one(text);
        assert!(!c.read, "{text}");
        assert_eq!(c.tool, UNNAMED);
        assert_eq!(c.quote, text.trim());
    }
    let named = one(r#"<tool_call>{"name": "react", "arguments": 3}</tool_call>"#);
    assert_eq!((named.read, named.tool.as_str()), (false, "react"));
}

#[test]
fn code_is_never_read_for_calls() {
    for text in [
        "Models write `<tool_call>` tags around a call.",
        "An example:\n```xml\n<tool_call>\n<function=react>\n</function>\n</tool_call>\n```\nThat is all.",
        "Inline ``<function=react></function>`` too.",
        "Unclosed fence:\n```\n<tool_call>",
    ] {
        assert!(text_calls(text, &names()).is_empty(), "{text}");
    }
    // A lone backtick is not code: what follows it is read.
    let c = one("It costs 5` <tool_call><function=react></function></tool_call>");
    assert_eq!(c.tool, "react");
    // After a closed fence, reading goes on.
    let c = one("```\n<tool_call>\n```\n<tool_call><function=react></function></tool_call>");
    assert!(c.read);
}

#[test]
fn tilde_fences_and_closing_fences_as_long_as_the_opening() {
    for text in [
        "~~~\n<tool_call><function=react></function></tool_call>\n~~~",
        "````\n```\n<tool_call><function=react></function></tool_call>\n````",
        "~~~~\n~~~\n<tool_call>\n",
    ] {
        assert!(text_calls(text, &names()).is_empty(), "{text}");
    }
    // A longer closing fence closes; reading goes on after it.
    let c = one("```\nx\n`````\n<tool_call><function=react></function></tool_call>");
    assert_eq!(c.tool, "react");
    // A tilde line does not close a backtick fence.
    let text = "```\n~~~\n<tool_call><function=react></function></tool_call>";
    assert!(text_calls(text, &names()).is_empty());
}

#[test]
fn calls_side_by_side_take_no_byte_twice() {
    for text in [
        "A <tool_call></tool_call>\n<tool_call></tool_call>",
        "A <function=react></function> <function=react></function>  ",
    ] {
        let found = text_calls(text, &names());
        assert_eq!(found.len(), 2, "{text}");
        assert!(found[0].span.end <= found[1].span.start, "{found:?}");
        assert_eq!(without_calls(text, &found), "A");
    }
}

#[test]
fn many_parameters_are_read_in_one_pass() {
    // Values that never close: each ends at the next parameter.
    let mut text = String::from("<function=read_file>");
    for i in 0..20_000 {
        text.push_str(&format!("<parameter=k{i}>v"));
    }
    let started = std::time::Instant::now();
    let c = one(&text);
    assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
    let Value::Object(fields) = input(&c) else {
        panic!("an object")
    };
    assert_eq!(fields.len(), 20_000);
    assert_eq!(fields["k19999"], Value::from("v"));
}
