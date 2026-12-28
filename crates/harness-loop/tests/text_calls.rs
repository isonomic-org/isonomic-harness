// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A call written as reply text is made as a call and never shown or
//! recorded as reply text; one that cannot be made is answered, so the
//! model is told.

mod common;
use common::*;
use harness_core::kits::runtime::tool_errors;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;

const QA: &str =
    "<tool_call> <function=react> <parameter=emoji> 👍 </parameter> </function> </tool_call>";

fn driver() -> Driver {
    let tools = vec![
        spec("react", ToolKind::Client, &[], Concurrency::Serial),
        spec("lookup", ToolKind::Engine, &[], Concurrency::Parallel),
    ];
    Driver::with_profile(Config::new(preset("test"), None, tools), Profile::Standard)
}

fn assistant(d: &Driver) -> Assistant {
    d.last_of(|e| match e {
        Event::Assistant(a) => Some(a.clone()),
        _ => None,
    })
    .expect("a reply")
}

fn result(d: &Driver) -> ToolResult {
    d.last_of(|e| match e {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    })
    .expect("a result")
}

fn reply_text(a: &Assistant) -> String {
    let texts = a.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

/// The text the live channel carried.
fn live(outs: &[Output]) -> String {
    let texts = outs.iter().filter_map(|o| match o {
        Output::Delta(d) if d.kind == DeltaKind::Text => Some(d.text.as_str()),
        _ => None,
    });
    texts.collect()
}

/// Streams `parts` as the reply, then ends it with `stop`.
fn stream(d: &mut Driver, parts: &[&str], stop: ModelStop) -> Vec<Output> {
    let mut outs = Vec::new();
    for p in parts {
        outs.extend(d.model(ModelEvent::Text((*p).into())));
    }
    outs.extend(d.done(stop));
    outs
}

/// The stream's bytes per block, which must match the content.
fn stream_matches(a: &Assistant) {
    for (i, b) in a.content.iter().enumerate() {
        let Block::Text { text } = b else { continue };
        let bytes: u32 = (a.stream.iter().filter(|c| c.0 as usize == i))
            .map(|c| c.1)
            .sum();
        assert_eq!(bytes as usize, text.len(), "block {i}");
    }
    assert!(a.stream.iter().all(|c| (c.0 as usize) < a.content.len()));
}

#[test]
fn thanks_gets_a_reaction_when_the_model_writes_the_call_as_text() {
    let mut d = driver();
    d.user("thanks");
    let outs = stream(
        &mut d,
        &["<tool_", "call> <function=react> ", &QA[29..]],
        ModelStop::End,
    );
    assert_eq!(live(&outs), "", "nothing of the call streams");
    let a = assistant(&d);
    assert!(a.content.is_empty(), "no reply text: {:?}", a.content);
    assert!(a.stream.is_empty());
    assert_eq!(d.runs.len(), 1, "the reaction is made");
    let (call, spec) = &d.runs[0];
    assert_eq!(spec.name, "react");
    assert_eq!(call.input, Value::object([("emoji", Value::from("👍"))]));
    let id = call.call.clone();
    d.tool_ok(&id, "Reacted.");
    let r = result(&d);
    assert_eq!(
        r.meta,
        Some(Value::object([("repaired", Value::from("text"))]))
    );
    assert_eq!(d.requests.len(), 2, "the reply goes on after the reaction");
    d.reply("");
    d.check();
}

#[test]
fn prose_before_a_call_written_as_text_is_the_reply() {
    let mut d = driver();
    d.user("Thanks, that worked!");
    let text = format!("You're welcome!\n\n{QA}\n");
    let outs = stream(
        &mut d,
        &[&text[..9], &text[9..30], &text[30..]],
        ModelStop::End,
    );
    let a = assistant(&d);
    assert_eq!(reply_text(&a), "You're welcome!");
    assert_eq!(
        live(&outs),
        reply_text(&a),
        "what was shown is what is kept"
    );
    stream_matches(&a);
    assert_eq!(d.runs.len(), 1);
    let id = d.runs[0].0.call.clone();
    d.tool_ok(&id, "Reacted.");
    d.check();
}

#[test]
fn text_after_a_call_streams_and_the_live_text_is_the_record() {
    let mut d = driver();
    d.user("Thanks!");
    let text = format!("Glad it helped. {QA}  Anything else? ");
    let mut parts: Vec<String> = vec![String::new()];
    for c in text.chars() {
        if parts.last().is_some_and(|p| p.len() >= 4) {
            parts.push(String::new());
        }
        parts.last_mut().unwrap().push(c);
    }
    let mut outs = Vec::new();
    for p in &parts[..parts.len() - 1] {
        outs.extend(d.model(ModelEvent::Text(p.clone())));
    }
    let before = live(&outs);
    assert!(before.starts_with("Glad it helped. Anything"), "{before}");
    outs.extend(d.model(ModelEvent::Text(parts[parts.len() - 1].clone())));
    outs.extend(d.done(ModelStop::End));
    let a = assistant(&d);
    assert_eq!(reply_text(&a), "Glad it helped. Anything else? ");
    assert_eq!(live(&outs), reply_text(&a));
    stream_matches(&a);
    let id = d.runs[0].0.call.clone();
    d.tool_ok(&id, "Reacted.");
    d.check();
}

#[test]
fn a_call_written_as_text_to_a_tool_not_offered_is_answered() {
    let mut d = driver();
    d.user("Dance?");
    d.reply("<tool_call><function=dance><parameter=style>waltz</parameter></function></tool_call>");
    assert!(reply_text(&assistant(&d)).is_empty());
    assert!(d.runs.is_empty());
    let r = result(&d);
    let err = r.error.expect("an error");
    assert_eq!(err.code, tool_errors::UNKNOWN);
    assert!(
        err.message.ends_with("never as reply text."),
        "{}",
        err.message
    );
    assert_eq!(d.requests.len(), 2, "the model is told and goes on");
    d.check();
}

#[test]
fn a_call_written_as_text_that_cannot_be_read_is_withheld_and_answered() {
    let mut d = driver();
    d.user("thanks");
    d.reply("Any time. <tool_call> <function=rea");
    assert_eq!(reply_text(&assistant(&d)), "Any time.");
    let r = result(&d);
    assert_eq!(r.error.expect("an error").code, tool_errors::INPUT);
    let call = d
        .last_of(|e| match e {
            Event::ToolCall(c) => Some(c.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(call.tool, harness_tools::repair::UNNAMED);
    assert_eq!(call.input_raw.as_deref(), Some("<tool_call> <function=rea"));
    assert_eq!(d.requests.len(), 2);
    d.check();
}

#[test]
fn an_unclosed_call_in_a_reply_cut_at_its_limit_is_not_run() {
    let mut d = driver();
    d.user("thanks");
    stream(
        &mut d,
        &["<tool_call>\n<function=react>\n<parameter=emoji>"],
        ModelStop::MaxTokens,
    );
    assert!(d.runs.is_empty());
    assert!(reply_text(&assistant(&d)).is_empty());
    assert!(result(&d).error.is_some());
    assert_eq!(d.requests.len(), 2, "asked again");
    d.check();
}

#[test]
fn a_reply_about_tool_call_tags_in_code_is_shown_as_written() {
    let mut d = driver();
    d.user("How do small models write calls?");
    let text = "They write `<tool_call>` tags:\n```xml\n<tool_call>\n<function=react>\n</function>\n</tool_call>\n```";
    let outs = stream(&mut d, &[&text[..20], &text[20..]], ModelStop::End);
    assert_eq!(live(&outs), text);
    assert_eq!(reply_text(&assistant(&d)), text);
    assert!(d.runs.is_empty());
    assert!(!d.types().iter().any(|t| t == "tool.call"));
    assert!(d.types().iter().any(|t| t == "turn.end"), "the turn ends");
    d.check();
}

#[test]
fn a_reply_that_is_only_a_fenced_call_object_is_made() {
    let mut d = driver();
    d.user("Look up the tide.");
    d.reply("```json\n{\"name\": \"lookup\", \"arguments\": {\"q\": \"tide\"}}\n```");
    assert!(assistant(&d).content.is_empty());
    assert_eq!(
        d.runs[0].0.input,
        Value::object([("q", Value::from("tide"))])
    );
    let id = d.runs[0].0.call.clone();
    d.tool_ok(&id, "High at noon.");
    d.check();
}
