// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Usage metering: failed attempts count, and a reply that reports no
//! usage is metered by its estimate.

mod common;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;

/// A driver whose token limit is 1, so the budget check before the second
/// reply step names what the meter holds.
fn metered() -> Driver {
    let now = spec("now", ToolKind::Engine, &[], Concurrency::Parallel);
    let mut cfg = Config::new(preset("test"), None, vec![now]);
    cfg.limits.tokens = Some(1);
    Driver::with(cfg)
}

fn usage(input: u64, output: u64) -> Usage {
    Usage {
        input_tokens: input,
        output_tokens: output,
        ..Usage::default()
    }
}

fn end_of(d: &Driver) -> TurnEnd {
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    end.expect("the turn ended")
}

fn step_end(d: &Driver, step: &StepId) -> StepEnd {
    let end = d.own().into_iter().find_map(|e| match &e.event {
        Event::StepEnd(s) if e.step.as_ref() == Some(step) => Some(s.clone()),
        _ => None,
    });
    end.expect("the step ended")
}

/// Calls `now` and answers it, ending the step with `done`.
fn call_now(d: &mut Driver, done: Usage) {
    d.model(ModelEvent::ToolCall {
        tool: "now".into(),
        input: "{}".into(),
    });
    d.model(ModelEvent::Done {
        stop: ModelStop::ToolUse,
        usage: done,
    });
    let call = d.runs.last().expect("the call ran").0.call.clone();
    d.tool_ok(&call, "10:00");
}

// T-RUN-25-1
#[test]
fn failed_attempt_usage_is_metered() {
    let mut d = metered();
    d.user("What time is it?");
    let step = d.step();
    d.model(ModelEvent::Usage(usage(900, 40)));
    let mut err = ErrorInfo::new(runtime::errors::MODEL_OVERLOADED, "Busy.");
    err.transient = true;
    d.model_error(err);
    let attempt = d.last_of(|e| match e {
        Event::Attempt(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(attempt.expect("the attempt").usage, Some(usage(900, 40)));
    d.wait_out();
    assert_eq!(d.step(), step, "the same step asks again");
    call_now(&mut d, usage(950, 120));
    let end = step_end(&d, &step);
    assert_eq!(end.usage, Some(usage(1_850, 160)));
    let turn = end_of(&d);
    assert_eq!(turn.stop, TurnStop::Budget);
    assert_eq!(turn.budget.expect("the hit").used, 2_010);
    assert_eq!(turn.usage, usage(1_850, 160));
    let reply = d.last_of(|e| match e {
        Event::Assistant(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(
        reply.unwrap().usage,
        Some(usage(950, 120)),
        "the reply's own"
    );
    d.check();
}

// T-RUN-25-2
#[test]
fn missing_usage_falls_back_to_estimate() {
    let mut d = metered();
    d.user("Write four hundred letters, then check the time.");
    let step = d.step();
    let estimate = d.last_request().estimate_tokens();
    let mut r = 1u64;
    let letter = |_| {
        r = r
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (b'a' + ((r >> 33) % 26) as u8) as char
    };
    let letters: String = (0..400).map(letter).collect();
    d.model(ModelEvent::Text(letters));
    call_now(&mut d, Usage::default());
    assert_eq!(step_end(&d, &step).usage, Some(Usage::default()));
    let turn = end_of(&d);
    assert_eq!(
        turn.usage,
        Usage::default(),
        "the recorded usage stays zero"
    );
    assert_eq!(turn.budget.expect("the hit").used, estimate + 100);
    d.check();
}
