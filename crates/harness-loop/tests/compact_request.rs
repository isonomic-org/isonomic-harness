// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A compaction the person asked for: marked while the session is idle,
//! made before the next reply step, and refused when it cannot help.

mod common;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;
use harness_preset::SummaryMode;

/// A window of 7,168 tokens, a budget of 6,092 and a low-water mark of
/// 4,264.
fn cfg(summaries: SummaryMode) -> Config {
    let mut p = preset("chat");
    p.display.enabled = false;
    p.compaction.budget_tokens = 100_000;
    p.compaction.summaries = summaries;
    p.compaction.keep_turns = 1;
    p.compaction.trim_over_bytes = 1_024;
    p.compaction.head_bytes = 256;
    p.compaction.tail_bytes = 128;
    let lookup = spec("lookup", ToolKind::Engine, &[], Concurrency::Serial);
    Config::new(p, None, vec![lookup]).with_context(8_192)
}

/// `n` turns that each look up a text of about `words` words.
fn turns(d: &mut Driver, n: usize, words: usize) {
    for i in 0..n {
        d.user(&format!("Look up number {i}."));
        d.call_tools(&[("lookup", &format!(r#"{{"n":{i}}}"#))]);
        let call = d.runs.last().unwrap().0.call.clone();
        d.tool_ok(&call, &format!("{i} {}", "word ".repeat(words)));
        d.reply("Found.");
        if d.s.running() {
            d.reply("Lookups");
        }
    }
}

/// The two numbers `Input::Compact` is accepted with.
fn accepted(outs: &[Output]) -> (u64, u64) {
    match outs {
        [Output::Report(Report::CompactAccepted {
            tokens_now,
            tokens_expected,
        })] => (*tokens_now, *tokens_expected),
        other => panic!("{other:?}"),
    }
}

fn compactions(d: &Driver) -> Vec<Compacted> {
    let own = d.own();
    let all = own.iter().filter_map(|e| match &e.event {
        Event::Compacted(c) => Some(c.clone()),
        _ => None,
    });
    all.collect()
}

#[test]
fn marked_session_compacts_under_budget() {
    let mut d = Driver::with(cfg(SummaryMode::Off));
    turns(&mut d, 12, 250);
    assert_eq!(compactions(&d), [], "the budget is not reached");
    let len = d.types().len();
    let outs = d.send(Input::Compact);
    let (now, expected) = accepted(&outs);
    assert!((4_300..=6_092).contains(&now), "{now}");
    assert!(expected <= 4_264, "{expected}");
    assert_eq!(d.types().len(), len, "nothing is logged");
    d.user("And one more thing.");
    let types = d.types().split_off(len);
    assert_eq!(
        types,
        ["turn.start", "user", "system", "compacted", "step.start"]
    );
    let c = compactions(&d).remove(0);
    assert!(c.tokens_after <= 4_264, "{}", c.tokens_after);
    // The estimates of the ask leave out only the message sent since.
    assert!(c.tokens_after.abs_diff(expected) < 200, "{expected} {c:?}");
    d.reply("Sure.");
    // Once: the next turn plans as ever.
    d.user("Thanks.");
    d.reply("Any time.");
    assert_eq!(compactions(&d).len(), 1);
    d.check();
}

/// Asked for, a summary runs although two before it were not kept, and
/// only on that step.
#[test]
fn an_asked_compaction_may_summarise_after_two_strikes() {
    let mut d = Driver::with(cfg(SummaryMode::On));
    // Two summaries over the budget, both empty.
    let mut strikes = 0;
    let mut i = 0;
    while strikes < 2 {
        d.user(&format!("Note {i}: {}", "word ".repeat(250)));
        i += 1;
        assert!(i < 40, "{strikes} summaries were tried");
        if purpose(&d) == Purpose::Summary {
            strikes += 1;
            d.done(ModelStop::End);
        }
        d.reply("Noted.");
        if d.s.running() {
            d.reply("Notes");
        }
    }
    d.user("Unasked.");
    let strikes = d.s.view().unwrap().summary_strikes();
    assert_eq!(strikes, 2);
    assert_eq!(purpose(&d), Purpose::Reply, "summaries are off");
    d.reply("Yes.");
    accepted(&d.send(Input::Compact));
    d.user("Asked.");
    assert_eq!(purpose(&d), Purpose::Summary);
    d.model(ModelEvent::Text("Goal: notes. Done: many.".into()));
    d.done(ModelStop::End);
    let c = compactions(&d).pop().expect("the summary is kept");
    assert!(c.summary.is_some());
    assert_eq!(purpose(&d), Purpose::Reply);
    d.reply("Done.");
    d.check();
}

/// The purpose of the running step.
fn purpose(d: &Driver) -> Purpose {
    let start = d.last_of(|e| match e {
        Event::StepStart(s) => Some(s.purpose.clone()),
        _ => None,
    });
    start.expect("a step")
}

#[test]
fn compact_is_refused_when_it_cannot_help() {
    let nothing = [Output::Refused(Refusal::NothingToCompact)];
    let mut d = Driver::with(cfg(SummaryMode::Off));
    assert_eq!(d.send(Input::Compact), nothing, "a new session");
    turns(&mut d, 1, 1_000);
    assert_eq!(d.send(Input::Compact), nothing, "one turn");
    let mut d = Driver::with(cfg(SummaryMode::Off));
    turns(&mut d, 2, 10);
    assert_eq!(d.send(Input::Compact), nothing, "under a quarter");
    // Typed text alone: with summaries off, nothing can be made shorter.
    let mut d = Driver::with(cfg(SummaryMode::Off));
    for _ in 0..4 {
        d.user(&"word ".repeat(800));
        d.reply("Noted.");
        if d.s.running() {
            d.reply("Notes");
        }
    }
    assert_eq!(d.send(Input::Compact), nothing, "nothing to trim");
    d.user("Hello.");
    assert_eq!(d.send(Input::Compact), [Output::Refused(Refusal::Busy)]);
    d.reply("Hi.");
    assert_eq!(compactions(&d), []);
    d.check();
}
