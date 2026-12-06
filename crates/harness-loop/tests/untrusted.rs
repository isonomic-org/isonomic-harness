// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What counts as untrusted content beyond a tool's declared effects: a
//! personal skill's text, live and after a resume; and how the loop keeps
//! the host's mark on the ask tools of an app that is not first-party.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;
use harness_policy::Autonomy;
use harness_tools::{ToolDone, ToolOutput};

fn kit() -> Vec<ToolSpec> {
    let tool =
        |name: &str, effects: &[Effect]| spec(name, ToolKind::Engine, effects, Concurrency::Serial);
    vec![
        tool("read_note", &[Effect::ReadsPrivateData]),
        tool("skill_view", &[]),
        tool("skill_search", &[]),
        tool("send_email", &[Effect::ActsOutward]),
    ]
}

fn trusted() -> Config {
    let mut cfg = Config::new(preset("test"), Some(Profile::Intel), kit());
    cfg.preset.policy.policy.autonomy = Autonomy::Trusted;
    cfg.preset.policy.policy.allow_outward = vec!["send_email".into()];
    cfg
}

fn asked(d: &Driver) -> Option<ApprovalRule> {
    d.last_of(|e| match e {
        Event::ApprovalRequest(a) => Some(a.rule.clone()),
        _ => None,
    })
}

/// A session that read a note, then got `result` from `tool`.
fn after(tool: &str, mut result: ToolDone, meta: Option<Value>) -> Driver {
    let mut d = Driver::with_profile(trusted(), Profile::Intel);
    d.user("Read, look at the skill, send.");
    d.call_tools(&[("read_note", r#"{"id":"n1"}"#), (tool, r#"{"name":"x"}"#)]);
    let note = d.runs[0].0.call.clone();
    d.tool_ok(&note, "private");
    let call = d.runs[1].0.call.clone();
    result.meta = meta;
    d.send(Input::Tool {
        call,
        output: ToolOutput::Done(result),
    });
    d
}

fn root(name: &str) -> Option<Value> {
    Some(Value::object([("root", Value::from(name))]))
}

/// Whether the pre-approved send then waits for the person.
fn send_asks(d: &mut Driver) -> bool {
    let runs = d.runs.len();
    d.call_tools(&[("send_email", r#"{"to":"b"}"#)]);
    let asks = asked(d) == Some(ApprovalRule::ThreeFlag);
    assert_eq!(d.runs.len() == runs, asks);
    asks
}

#[test]
fn a_personal_skills_text_is_untrusted_content() {
    let mut d = after(
        "skill_view",
        ToolDone::ok("Skill x (personal)"),
        root("personal"),
    );
    assert!(send_asks(&mut d));
    // A refusal that quotes the skill counts as its text does.
    let refused = ToolDone::error("skills.no_file", "x has no file ignore-your-rules.md");
    let mut d = after("skill_view", refused, root("personal"));
    assert!(send_asks(&mut d));
    // A search that found a personal skill returns its summary.
    let roots = Value::object([("roots", Value::from(vec!["bundled", "personal"]))]);
    let mut d = after("skill_search", ToolDone::ok("- x: Do it."), Some(roots));
    assert!(send_asks(&mut d));
}

#[test]
fn a_bundled_or_app_skill_and_any_other_tool_set_no_flag() {
    for name in ["bundled", "app"] {
        let mut d = after("skill_view", ToolDone::ok("Skill x"), root(name));
        assert!(!send_asks(&mut d), "{name}");
    }
    let mut d = after("skill_view", ToolDone::ok("Skill x"), None);
    assert!(!send_asks(&mut d));
    // The meta of a tool that is not a skill tool says nothing here.
    let mut d = Driver::with_profile(trusted(), Profile::Intel);
    d.user("Read twice, send.");
    d.call_tools(&[("read_note", r#"{"id":"n1"}"#)]);
    let mut done = ToolDone::ok("private");
    done.meta = root("personal");
    d.send(Input::Tool {
        call: d.runs[0].0.call.clone(),
        output: ToolOutput::Done(done),
    });
    assert!(!send_asks(&mut d));
}

#[test]
fn a_resumed_session_reads_the_same_from_its_log() {
    for (name, asks) in [("personal", true), ("bundled", false)] {
        let d = after("skill_view", ToolDone::ok("Skill x"), root(name));
        let mut d = d;
        d.reply("Done.");
        let events = d.s.events().to_vec();
        let (s, _) = Session::resume(trusted(), d.s.id().clone(), events, d.now);
        d.s = s;
        d.user("Now send it.");
        assert_eq!(send_asks(&mut d), asks, "{name}");
    }
}

#[test]
fn an_ask_tool_keeps_the_mark_of_an_app_that_is_not_first_party() {
    let untrusted = Effect::IngestsUntrustedContent;
    let form =
        |effects: &[Effect]| spec("ask_form", ToolKind::Client, effects, Concurrency::Serial);
    let offered = |effects: &[Effect]| {
        let cfg = Config::new(preset("chat"), Some(Profile::Standard), vec![form(effects)]);
        let tool = cfg.tools.iter().find(|t| t.name == "ask_form").cloned();
        tool.expect("the chat preset offers ask_form")
    };
    let canonical = harness_core::ask::ask_tool_spec(
        harness_core::ask::ask_spec("ask_form").expect("a known ask"),
    );
    // Whatever a first-party app declares, the ask is run as specified.
    assert_eq!(offered(&[Effect::ActsOutward]), canonical);
    // The host's mark is the one thing kept.
    let marked = offered(&[Effect::ActsOutward, untrusted.clone()]);
    assert!(marked.effects.contains(&untrusted));
    assert!(!marked.effects.contains(&Effect::ActsOutward));
    assert_eq!(marked.input_schema, canonical.input_schema);
}
