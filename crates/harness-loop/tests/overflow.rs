// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The model server finds a request longer than its context: the window
//! shrinks to 85, then 70 percent, the thread is compacted to its
//! low-water mark and a new reply step asks again; a third overflow, or
//! one with the window unknown, ends the turn.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;
use harness_preset::SummaryMode;

const OVERFLOW: &str = runtime::errors::CONTEXT_OVERFLOW;
const GAVE_UP: &str = "The conversation is too long for the model, and making room did not help. Start a new conversation or ask for a shorter answer.";

/// The chat preset with a 1,024-token reply and a budget the window
/// always undercuts, without summaries or display tools, on a model of
/// `context` tokens (unknown with `None`).
fn driver(context: Option<u64>) -> Driver {
    let mut p = preset("chat");
    p.display.enabled = false;
    p.compaction.budget_tokens = 100_000;
    p.compaction.summaries = SummaryMode::Off;
    let lookup = spec("lookup", ToolKind::Engine, &[], Concurrency::Serial);
    let mut cfg = Config::new(p, None, vec![lookup]);
    if let Some(c) = context {
        cfg = cfg.with_context(c);
    }
    Driver::with(cfg)
}

/// Text of about `tokens` tokens.
fn text(tokens: usize) -> String {
    "word ".repeat(tokens * 8 / 11)
}

/// `n` finished turns of about 1,200 tokens each, titled. Five of them
/// pass the soft budget of 6,092 tokens (85 percent of the window) but
/// fit the window, and with summaries off and nothing to trim they stay.
fn old_turns(d: &mut Driver, n: usize) {
    for i in 0..n {
        d.user(&format!("{} Note {i}.", text(1_200)));
        d.reply("Noted.");
        if d.s.running() {
            d.reply("Notes");
        }
    }
}

fn overflow() -> ErrorInfo {
    ErrorInfo::new(
        OVERFLOW,
        "The request has 7400 tokens; the model takes 7168.",
    )
}

fn turn_end(d: &Driver) -> TurnEnd {
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    end.expect("the turn ended")
}

/// The types of the events after the `n`-th of the session's own.
fn types_after(d: &Driver, n: usize) -> Vec<String> {
    d.types().split_off(n)
}

// T-RUN-17-1
#[test]
fn overflow_compacts_and_resends() {
    let mut d = driver(Some(8192));
    old_turns(&mut d, 5);
    d.user("Look it up twice.");
    for _ in 0..2 {
        d.call_tools(&[("lookup", r#"{"q":"x"}"#)]);
        let call = d.runs.last().unwrap().0.call.clone();
        d.tool_ok(&call, "Found.");
    }
    let failed = d.step();
    let before = d.last_request().estimate_tokens();
    assert!(
        (6_093..=7_168).contains(&before),
        "it fit the window: {before}"
    );
    let len = d.types().len();
    d.model_error(overflow());
    assert_eq!(
        types_after(&d, len),
        ["attempt", "step.end", "compacted", "step.start"]
    );
    let attempt = d.last_of(|e| match e {
        Event::Attempt(a) => Some(a.clone()),
        _ => None,
    });
    let attempt = attempt.unwrap();
    assert_eq!(attempt.error.unwrap().code, OVERFLOW);
    assert!(attempt.will_retry);
    assert_eq!(d.s.view().unwrap().overflows(), 1);
    assert_ne!(d.step(), failed, "a new step asks");
    let after = d.last_request().estimate_tokens();
    assert!(after <= 6_092 && after < before, "{before} then {after}");
    d.reply("Found it.");
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Done);
    assert_eq!(end.steps, 3, "the new step is not counted");
    d.check();
}

// T-RUN-17-2
#[test]
fn third_overflow_fails_turn() {
    let mut d = driver(Some(8192));
    old_turns(&mut d, 5);
    let asked = d.requests.len();
    d.user("Hi");
    for _ in 0..3 {
        d.model_error(overflow());
    }
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Failed);
    let err = end.error.unwrap();
    assert_eq!(
        (err.code.as_str(), err.message.as_str()),
        (OVERFLOW, GAVE_UP)
    );
    assert_eq!(d.requests.len() - asked, 3, "exactly three requests");
    assert_eq!(d.s.view().unwrap().overflows(), 2);
    d.check();
}

// T-RUN-17-3
#[test]
fn overflow_factor_derives_from_log() {
    // Two overflows in earlier turns; with nothing to leave out, each
    // ends its turn.
    let mut d = driver(Some(8192));
    for _ in 0..2 {
        d.user("Hi");
        d.model_error(overflow());
        let err = turn_end(&d).error.unwrap();
        assert_eq!(err.code, runtime::errors::CONTEXT_TOO_LARGE);
    }
    let events = d.s.events().to_vec();
    assert_eq!(harness_log::view::overflows(&events), 2);
    let mut p = preset("chat");
    p.display.enabled = false;
    p.compaction.budget_tokens = 100_000;
    let lookup = spec("lookup", ToolKind::Engine, &[], Concurrency::Serial);
    let cfg = Config::new(p, None, vec![lookup]).with_context(8192);
    let (s, _) = Session::resume(cfg, SessionId::from("ses_0001"), events, d.now);
    assert_eq!(s.view().unwrap().overflows(), 2);
    let mut r = Driver {
        s,
        now: d.now,
        requests: Vec::new(),
        runs: Vec::new(),
        outs: Vec::new(),
    };
    // A message larger than 70 percent of the 7,168-token window: the
    // plan says it needs more than the window it has, which is 5,017.
    r.user(&text(5_400));
    let end = turn_end(&r);
    let err = end.error.unwrap();
    assert_eq!(err.code, runtime::errors::CONTEXT_TOO_LARGE);
    assert!(
        err.message.contains("the model takes 5017."),
        "{}",
        err.message
    );
    assert!(r.requests.is_empty());
}

#[test]
fn overflow_with_unknown_window_fails() {
    let mut d = driver(None);
    d.user("Hi");
    let len = d.types().len();
    d.model_error(overflow());
    assert_eq!(types_after(&d, len), ["attempt", "step.end", "turn.end"]);
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Failed);
    let err = end.error.unwrap();
    assert_eq!(
        (err.code.as_str(), err.message.as_str()),
        (OVERFLOW, GAVE_UP)
    );
    assert_eq!(d.requests.len(), 1);
    d.check();
}
