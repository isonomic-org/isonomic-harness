// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The wrap-up reply: a turn the step limit ends after tool calls gets
//! one more short answer that runs no tool.

mod common;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop, Part};
use harness_loop::*;

const PNG: &str = r#"{"q":"x"}"#;

/// A driver whose turns may take `steps` steps, with the wrap-up on.
fn driver(steps: u32, edit: impl FnOnce(&mut Config)) -> Driver {
    let mut p = preset("test");
    p.wrap_up = true;
    let engine = |name: &str, effects: &[Effect]| {
        spec(name, ToolKind::Engine, effects, Concurrency::Serial)
    };
    let tools = vec![
        engine("lookup", &[]),
        engine("send_email", &[Effect::ActsOutward]),
    ];
    let mut cfg = Config::new(p, None, tools);
    cfg.limits.steps = Some(steps.into());
    edit(&mut cfg);
    Driver::with(cfg)
}

/// One step that looks something up and gets `found`.
fn lookup(d: &mut Driver, found: &str) {
    d.call_tools(&[("lookup", PNG)]);
    let call = d.runs.last().expect("the call ran").0.call.clone();
    d.tool_ok(&call, found);
}

fn turn_end(d: &Driver) -> TurnEnd {
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    end.expect("the turn ended")
}

fn notices(d: &Driver) -> usize {
    let own = d.own();
    let notice = |e: &&&SessionEvent| {
        matches!(&e.event, Event::System(s)
            if s.origin == SystemOrigin::Notice && s.text == runtime::WRAP_UP_NOTICE)
    };
    own.iter().filter(notice).count()
}

/// The turn ended as the step limit ends one.
fn assert_step_budget(d: &Driver, steps: u32) {
    let end = turn_end(d);
    assert_eq!(end.stop, TurnStop::Budget);
    assert_eq!(end.steps, steps, "the wrap-up is not counted");
    let hit = end.budget.clone().expect("the hit");
    assert_eq!(
        (hit.kind, hit.used),
        (BudgetKind::Steps, u64::from(steps)),
        "the step limit's own hit"
    );
    assert_eq!(
        end.reason.as_deref(),
        Some("the turn reached its steps budget.")
    );
}

#[test]
fn wrap_up_step_keeps_prefix_and_runs_no_tool() {
    let mut d = driver(2, |_| {});
    d.user("Look it up twice.");
    lookup(&mut d, "One.");
    let last = d.last_request().clone();
    lookup(&mut d, "Two.");
    assert!(d.s.running(), "the wrap-up step runs");
    assert_eq!(notices(&d), 1);
    let start = d.last_of(|e| match e {
        Event::StepStart(s) => Some(s.clone()),
        _ => None,
    });
    let start = start.expect("the wrap-up step");
    assert_eq!(start.purpose, Purpose::Reply);
    assert_eq!(start.tools, None, "the tool list is the turn's");
    assert_eq!(start.params.max_output_tokens, 256);
    assert_eq!(start.params.reasoning, Reasoning::Off);
    let wrap = d.last_request().clone();
    assert_eq!(wrap.system, last.system);
    assert_eq!(wrap.tools, last.tools);
    assert_eq!(wrap.messages[..last.messages.len()], last.messages[..]);
    let asked = wrap.messages.last().expect("the notice");
    assert_eq!(asked.role, harness_log::Role::User);
    assert!(
        matches!(&asked.content[..], [Part::Context { text }] if text == runtime::WRAP_UP_NOTICE),
        "{asked:?}"
    );
    d.reply("I found one and two.");
    assert_step_budget(&d, 2);
    assert_eq!(d.runs.len(), 2);
    assert!(texts(&d.history()).contains(&"I found one and two.".to_owned()));
    d.check();
}

#[test]
fn no_wrap_up_for_token_budget() {
    // Tokens and steps are spent at once: tokens decide.
    for steps in [1, 9] {
        let mut d = driver(steps, |cfg| cfg.limits.tokens = Some(100));
        d.user("Look it up.");
        lookup(&mut d, "One.");
        assert!(!d.s.running());
        assert_eq!(notices(&d), 0);
        assert_eq!(turn_end(&d).stop, TurnStop::Budget);
        d.check();
    }
    // Off, the step limit ends the turn at once.
    let mut d = driver(1, |cfg| cfg.preset.wrap_up = false);
    d.user("Look it up.");
    lookup(&mut d, "One.");
    assert!(!d.s.running());
    assert_eq!(notices(&d), 0);
    assert_step_budget(&d, 1);
    d.check();
}

#[test]
fn wrap_up_call_is_not_run() {
    let mut d = driver(1, |_| {});
    d.user("Look it up and send it.");
    lookup(&mut d, "One.");
    d.model(ModelEvent::Text("Sending.".into()));
    d.call_tools(&[("send_email", PNG), ("lookup", PNG)]);
    assert_step_budget(&d, 1);
    assert_eq!(d.runs.len(), 1, "only the first step's call ran");
    let own = d.own();
    let refused: Vec<&ToolResult> = own
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) if r.outcome == ToolOutcome::Error => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(refused.len(), 2);
    for r in refused {
        assert_eq!(
            r.error.as_ref().map(|e| e.code.as_str()),
            Some(runtime::errors::TOOL_NOT_NOW)
        );
    }
    assert!(!d.types().iter().any(|t| t.starts_with("approval")));
    d.check();
}

/// Whatever becomes of the wrap-up, the turn ends with its step budget.
#[test]
fn a_failed_wrap_up_still_ends_with_the_budget() {
    type End = fn(&mut Driver);
    let ends: [End; 3] = [
        |d| {
            d.model_error(ErrorInfo::new("model.failed", "It broke."));
        },
        |d| {
            d.done(ModelStop::End);
            if d.s.running() {
                d.done(ModelStop::End);
            }
        },
        |d| {
            d.model(ModelEvent::Text("Half an ans".into()));
            d.done(ModelStop::MaxTokens);
        },
    ];
    for end in ends {
        let mut d = driver(1, |_| {});
        d.user("Look it up.");
        lookup(&mut d, "One.");
        end(&mut d);
        assert!(!d.s.running());
        assert_eq!(notices(&d), 1);
        assert_step_budget(&d, 1);
        d.check();
    }
}

/// A person who cancels the wrap-up cancelled the turn.
#[test]
fn a_cancelled_wrap_up_ends_cancelled() {
    let mut d = driver(1, |_| {});
    d.user("Look it up.");
    lookup(&mut d, "One.");
    d.send(Input::Cancel);
    assert!(!d.s.running());
    assert_eq!(turn_end(&d).stop, TurnStop::Cancelled);
    d.check();
}

/// The model server refusing the last allowed step as too long is not the
/// step limit's to stop: the step is asked again after a compaction.
#[test]
fn an_overflow_at_the_step_limit_is_still_asked_again() {
    let mut d = driver(1, |cfg| {
        let c = std::mem::replace(cfg, Config::new(preset("test"), None, Vec::new()));
        *cfg = c.with_context(8192);
    });
    for i in 0..3 {
        d.user(&format!("{} {i}", "word ".repeat(300)));
        d.reply("Noted.");
        if d.s.running() {
            d.reply("Notes");
        }
    }
    d.user("And now?");
    let failed = d.step();
    d.model_error(ErrorInfo::new(
        runtime::errors::CONTEXT_OVERFLOW,
        "The request is too long.",
    ));
    assert!(d.s.running(), "{:?}", turn_end(&d));
    assert_ne!(d.step(), failed);
    d.check();
}
