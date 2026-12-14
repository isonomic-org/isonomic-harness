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
