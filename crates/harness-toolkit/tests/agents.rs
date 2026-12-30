// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `agents` kit (AGT-02, AGT-03, AGT-08, AGT-16, AGT-32): the task
//! check, the helper's tools and the report.

use harness_core::ask::user::ask_user_spec;
use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::display::DISPLAY_SPECS;
use harness_core::future::BoxFuture;
use harness_core::kits::agents::AGENTS_SPECS;
use harness_core::kits::memory::MEMORY_SPECS;
use harness_core::kits::{
    BROWSER_SPECS, COMPUTER_SPECS, CONNECTION_SPECS, FILES_SPECS, RUNTIME_SPECS, WEB_SPECS,
};
use harness_core::lists::{plan_spec, todo_spec};
use harness_core::shell::SHELL_SPECS;
use harness_core::*;
use harness_toolkit::agents::*;
use harness_tools::{ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

fn poll<T>(f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut f = f;
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("the fake helpers answer at once"),
    }
}

fn cx() -> ToolCtx {
    ToolCtx {
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
        session: SessionId::from("ses_a"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 0,
        child: None,
    }
}

fn text(done: &ToolDone) -> String {
    let texts = done.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

fn engine(name: &str, effects: Vec<Effect>, scope: Option<ScopeKind>) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: String::new(),
        input_schema: Value::Null,
        kind: ToolKind::Engine,
        effects,
        concurrency: Concurrency::Parallel,
        scope,
    }
}

/// Every tool spec of every built-in kit.
fn kit_specs() -> Vec<ToolSpec> {
    let kits = FILES_SPECS.iter().chain(WEB_SPECS).chain(BROWSER_SPECS);
    let kits = kits
        .chain(SHELL_SPECS)
        .chain(MEMORY_SPECS)
        .chain(AGENTS_SPECS);
    let mut specs: Vec<ToolSpec> = kits.map(|k| k.tool_spec()).collect();
    specs.extend(COMPUTER_SPECS.iter().map(|k| k.tool_spec()));
    specs.extend(RUNTIME_SPECS.iter().map(|p| p.tool_spec()));
    specs.extend(CONNECTION_SPECS.iter().map(|p| p.tool_spec()));
    specs
}

// T-AGT-02-3
#[test]
fn empty_task_is_refused_before_any_child() {
    let helpers = Arc::new(FakeHelpers::default());
    let kit = AgentsKit::new(helpers.clone());
    let tool = &kit.tools()[0];
    let input = Value::object([("task", Value::from("   "))]);
    let ToolOutput::Done(done) = poll(tool.call(&input, &cx())) else {
        panic!("a result")
    };
    assert_eq!(
        done.error.as_ref().map(|e| e.code.as_str()),
        Some("tool.input")
    );
    assert_eq!(text(&done), "delegate_task needs a `task`.");
    assert!(helpers.requests().is_empty());
}

#[test]
fn a_task_reaches_the_helpers_and_the_report_comes_back() {
    let helpers = Arc::new(FakeHelpers::default());
    let kit = AgentsKit::new(helpers.clone());
    let tool = &kit.tools()[0];
    let input = Value::object([("task", Value::from("Find the port."))]);
    let ToolOutput::Done(done) = poll(tool.call(&input, &cx())) else {
        panic!("a result")
    };
    assert_eq!(done.outcome, ToolOutcome::Ok);
    assert_eq!(
        text(&done),
        format!("The helper finished.\n{ACCOUNT_LINE}\nok")
    );
    let child = done.meta.as_ref().and_then(|m| m.get("child"));
    assert_eq!(child.and_then(Value::as_str), Some("sub_0001"));
    let asked = helpers.requests();
    assert_eq!(
        (asked[0].task.as_str(), asked[0].title.as_str()),
        ("Find the port.", "Find the port.")
    );
    assert_eq!(asked[0].parent.call, CallId::from("cal_0001"));
    helpers.then(Err(HelperRefusal::TooMany { max: 2 }));
    let ToolOutput::Done(done) = poll(tool.call(&input, &cx())) else {
        panic!("a result")
    };
    assert_eq!(done.error.map(|e| e.code), Some("delegate.too_many".into()));
    assert!(done.meta.is_none(), "a refusal sets no flag");
}

// T-AGT-03-1
#[test]
fn no_admitted_child_tool_has_a_forbidden_effect() {
    let mut all = kit_specs();
    all.push(ask_user_spec());
    all.extend(ASK_SPECS.iter().map(ask_tool_spec));
    all.extend(DISPLAY_SPECS.iter().map(|d| d.tool_spec()));
    all.push(engine(
        "present_files",
        vec![Effect::ReadsPrivateData],
        None,
    ));
    all.push(engine("schedule", Vec::new(), None));
    all.push(todo_spec());
    all.push(plan_spec());
    all.push(engine("now", Vec::new(), None));
    let kept = child_tools(&all);
    for s in &kept {
        let bad = [Effect::ModifiesData, Effect::ExecutesCode];
        assert!(!s.effects.iter().any(|e| bad.contains(e)), "{}", s.name);
    }
    let names: Vec<&str> = kept.iter().map(|s| s.name.as_str()).collect();
    for never in [
        "delegate_task",
        "ask_user",
        "ask_form",
        "show_table",
        "present_files",
        "schedule",
    ] {
        assert!(!names.contains(&never), "{never}");
    }
    assert!(names.contains(&"todo") && names.contains(&"now"));
}

// T-AGT-03-2
#[test]
fn fetch_tools_pass_and_action_tools_do_not() {
    let specs = [
        engine("read_url", vec![Effect::ActsOutward], Some(ScopeKind::Web)),
        engine(
            "page_click",
            vec![Effect::ActsOutward],
            Some(ScopeKind::Site),
        ),
        engine(
            "run_command",
            vec![Effect::ExecutesCode],
            Some(ScopeKind::Folder),
        ),
    ];
    let kept: Vec<String> = child_tools(&specs).into_iter().map(|s| s.name).collect();
    assert_eq!(kept, ["read_url"]);
}

// T-AGT-16-3
#[test]
fn ask_widgets_are_not_offered_to_a_child() {
    let parent: Vec<ToolSpec> = ASK_SPECS.iter().map(ask_tool_spec).collect();
    let kept = child_tools(&parent);
    for widget in [
        "ask_form",
        "ask_decisions",
        "ask_time_slot",
        "ask_period",
        "ask_amount",
    ] {
        assert!(!kept.iter().any(|s| s.name == widget), "{widget}");
    }
}

// T-AGT-08-1
#[test]
fn report_cap_uses_half_the_window_per_child() {
    assert_eq!(report_cap(16_000, 20_000, 1), 10_000);
    assert_eq!(report_cap(16_000, 20_000, 2), 5_000);
    assert_eq!(report_cap(16_000, 1_200, 1), 2_000);
}

fn ended(stop: HelperStop) -> HelperEnd {
    HelperEnd {
        child: SessionId::from("ses_0002"),
        stop,
        reply: Some("A".into()),
        steps: 2,
        usage: Usage::default(),
        needed_person: 0,
        cap: 16_384,
    }
}

// T-AGT-08-2
#[test]
fn report_first_line_follows_the_stop() {
    use HelperStop::*;
    let cases = [
        (Done, "The helper finished.", None),
        (
            Steps,
            "The helper ran out of room.",
            Some("delegate.failed"),
        ),
        (Wall, "The helper ran out of room.", Some("delegate.failed")),
        (
            Tokens,
            "The helper ran out of room.",
            Some("delegate.failed"),
        ),
        (Stopped, "The helper was stopped.", Some("delegate.stopped")),
        (Failed, "The helper failed.", Some("delegate.failed")),
    ];
    for (stop, line, want) in cases {
        let done = report(&ended(stop));
        assert_eq!(
            text(&done),
            format!("{line}\n{ACCOUNT_LINE}\nA"),
            "{stop:?}"
        );
        assert_eq!(
            done.error.as_ref().map(|e| e.code.as_str()),
            want,
            "{stop:?}"
        );
        assert_eq!(code(&stop), want);
    }
    let cancelled = report(&ended(Cancelled));
    assert_eq!(cancelled.outcome, ToolOutcome::Cancelled);
    let mut silent = ended(Done);
    silent.reply = None;
    assert!(text(&report(&silent)).ends_with(NO_REPORT));
}

#[test]
fn a_long_report_is_cut_to_the_cap() {
    let mut long = ended(HelperStop::Done);
    long.reply = Some("word ".repeat(2_000));
    long.cap = REPORT_FLOOR;
    let done = report(&long);
    assert!(done.truncated.is_some());
    assert!(text(&done).len() < 2 * REPORT_FLOOR);
}

// T-AGT-32-1
#[test]
fn no_team_tools_are_registered() {
    for s in kit_specs() {
        let n = s.name.as_str();
        assert!(!n.starts_with("team_"), "{n}");
        assert!(![
            "send_message",
            "list_agents",
            "wait_agent",
            "interrupt_agent"
        ]
        .contains(&n));
    }
}
