// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Budgets, the window and the session's view of its history.

mod common;
use common::*;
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
