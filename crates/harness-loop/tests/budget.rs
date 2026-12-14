// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Budgets, the window and the session's view of its history.

mod common;
use common::*;
use harness_core::*;
use harness_log::history::request_for;
use harness_loop::*;

// RUN-02
#[test]
fn idle_view_is_dropped_and_rebuilt() {
    let mut d = Driver::new(vec![]);
    d.user("Hello there.");
    d.reply("Hi.");
    // The title step, when the preset runs one.
    while d.s.running() {
        d.reply("Greetings");
    }
    assert!(d.s.view().is_some());
    // Not yet idle long enough.
    d.advance(VIEW_IDLE_MS - 1_000);
    d.send(Input::Tick);
    assert!(d.s.view().is_some(), "dropped too early");
    d.advance(1_000);
    d.send(Input::Tick);
    assert!(d.s.view().is_none(), "an idle session drops its view");
    // The next input builds it again first, and the request is the one
    // the log rebuilds.
    d.user("And again.");
    let view = d.s.view().expect("rebuilt");
    assert_eq!(view.system(), d.last_request().system);
    let (step, req) = d.requests.last().unwrap().clone();
    let want = request_for(d.s.events(), &step).unwrap();
    assert_eq!(want.bytes(), req.bytes());
    assert_eq!(req.messages.len(), 3, "{:?}", req.messages);
    d.reply("Hi again.");
    // A tick during a turn never drops it.
    d.user("One more.");
    d.advance(2 * VIEW_IDLE_MS);
    d.send(Input::Tick);
    assert!(d.s.view().is_some(), "a running turn keeps its view");
    d.reply("Done.");
    d.check();
}

fn sized(context: u64, output: u32, budget: u64) -> Config {
    let mut p = preset("chat");
    p.compaction.budget_tokens = budget;
    p.model.max_output_tokens = output;
    Config::new(p, None, vec![]).with_context(context)
}

// T-RUN-06-1
#[test]
fn budget_numbers_small_window() {
    let cfg = sized(8_192, 1_024, 24_000);
    assert_eq!(cfg.window_after(0), Some(7_168));
    assert_eq!(cfg.budget_after(0), 6_092);
    assert_eq!(cfg.low_water_after(0), 4_264);
    assert_eq!(cfg.compaction_budget(), 6_092);
    // The output limit is more than half the context: half is kept.
    let cfg = sized(4_096, 4_096, 24_000);
    assert_eq!(cfg.window_after(0), Some(2_048));
    assert_eq!(cfg.budget_after(0), 1_740);
    assert_eq!(cfg.low_water_after(0), 1_218);
    // No context known: no window, the preset's budget.
    let cfg = sized(0, 1_024, 24_000);
    assert_eq!(cfg.window_after(0), None);
    assert_eq!(cfg.budget_after(0), 24_000);
    assert_eq!(cfg.low_water_after(0), 16_800);
    // After overflows the window shrinks to 85, then 70 percent.
    let cfg = sized(8_192, 1_024, 24_000);
    assert_eq!(cfg.window_after(1), Some(6_092));
    assert_eq!(cfg.window_after(2), Some(5_017));
    assert_eq!(cfg.window_after(5), Some(5_017));
}

/// A session on a model with `context` tokens and an output limit of
/// 1,000, without display tools.
fn small(context: u64) -> Driver {
    let mut p = preset("test");
    p.model.max_output_tokens = 1_000;
    p.display.enabled = false;
    Driver::with(Config::new(p, None, vec![]).with_context(context))
}

// T-RUN-16-2
#[test]
fn too_large_turn_sends_nothing() {
    use harness_log::tokens::{request_twelfths, Rate};
    // The request of a one-letter message, on a roomy model.
    let mut d = small(100_000);
    d.user("x");
    let one = request_twelfths(d.last_request(), Rate::default());
    // Each more letter is 3 twelfths: 2,500 tokens is 27,262 to 27,272.
    let n = 1 + (27_262 - one).div_ceil(3) as usize;
    let mut d = small(3_000);
    let before = d.requests.len();
    let outs = d.user(&"x".repeat(n));
    assert_eq!(d.requests.len(), before, "nothing is sent");
    assert!(!outs.iter().any(|o| matches!(o, Output::Request { .. })));
    let end = d.last_of(|e| match e {
        harness_core::Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    let end = end.expect("the turn ended");
    assert_eq!(end.stop, harness_core::TurnStop::Failed);
    let err = end.error.expect("an error");
    assert_eq!(err.code, harness_core::runtime::errors::CONTEXT_TOO_LARGE);
    assert!(err.message.contains("about 2500 tokens"), "{}", err.message);
    assert!(err.message.contains("takes 2000"), "{}", err.message);
    d.check();
}

/// The `step.start` of the request `step` made.
fn start_of(d: &Driver, step: &StepId) -> StepStart {
    let start = d.s.events().iter().find_map(|e| match &e.event {
        Event::StepStart(s) if e.step.as_ref() == Some(step) => Some(s.clone()),
        _ => None,
    });
    start.expect("a step.start")
}

// T-RUN-07-3
#[test]
fn tool_list_changes_only_at_turn_start() {
    let now = spec("now", ToolKind::Engine, &[], Concurrency::Parallel);
    let note = spec("note", ToolKind::Client, &[], Concurrency::Parallel);
    let mut d = Driver::with(Config::new(preset("test"), None, vec![now.clone()]));
    d.user("What time is it?");
    let first = d.step();
    assert!(start_of(&d, &first).tools.is_some());
    d.call_tools(&[("now", "{}")]);
    let call = d.runs[0].0.call.clone();
    d.tool_ok(&call, "10:00");
    // Step 2 runs; a client tool is registered while it does.
    let second = d.step();
    assert_ne!(first, second);
    let tools = d.last_request().tools.clone();
    let system = d.last_request().system.clone();
    d.send(Input::Tools(vec![now.clone(), note.clone()]));
    d.call_tools(&[("now", "{}")]);
    let call = d.runs[1].0.call.clone();
    d.tool_ok(&call, "10:01");
    // Step 3 keeps the turn's tool list and system text.
    let third = d.step();
    assert_ne!(second, third);
    assert!(start_of(&d, &second).tools.is_none());
    assert!(start_of(&d, &third).tools.is_none());
    assert_eq!(d.last_request().tools, tools);
    assert_eq!(d.last_request().system, system);
    d.reply("It is ten.");
    while d.s.running() {
        d.reply("Time");
    }
    // The next turn's first step lists the new set.
    d.user("And now?");
    let next = d.step();
    let listed: Vec<String> = start_of(&d, &next)
        .tools
        .expect("the new list")
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert!(listed.contains(&"note".to_string()), "{listed:?}");
    assert_eq!(d.last_request().tools.len(), listed.len());
    d.check();
}

fn turn_end(d: &Driver) -> TurnEnd {
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    end.expect("the turn ended")
}

// T-RUN-01-2
#[test]
fn tool_use_without_calls_ends_turn() {
    let mut d = Driver::new(vec![]);
    d.user("Say ok.");
    d.model(harness_log::ModelEvent::Text("ok".into()));
    d.done(harness_log::ModelStop::ToolUse);
    let assistant = d.last_of(|e| match e {
        Event::Assistant(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(assistant.expect("the reply").stop, StopReason::End);
    let outcome = d.last_of(|e| match e {
        Event::StepEnd(s) => Some(s.outcome.clone()),
        _ => None,
    });
    // The last step.end is the reply's, or the title's after it: both
    // complete.
    assert_eq!(outcome, Some(StepOutcome::Complete));
    assert_eq!(turn_end(&d).stop, TurnStop::Done);
    d.check();
}

// T-RUN-01-3
#[test]
fn steps_budget_stops_before_next_request() {
    let now = spec("now", ToolKind::Engine, &[], Concurrency::Parallel);
    let mut cfg = Config::new(preset("test"), None, vec![now]);
    cfg.limits.steps = Some(2);
    let mut d = Driver::with(cfg);
    d.user("What time is it?");
    for n in 0..2 {
        d.call_tools(&[("now", "{}")]);
        let call = d.runs[n].0.call.clone();
        d.tool_ok(&call, "10:00");
    }
    assert_eq!(d.requests.len(), 2, "no third request");
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Budget);
    assert_eq!(end.budget.expect("the hit").kind, BudgetKind::Steps);
    d.check();
}
