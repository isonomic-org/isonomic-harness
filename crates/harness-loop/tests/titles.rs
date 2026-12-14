// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Titles: what a title step's reply is cleaned to.

mod common;
use common::*;
use harness_core::*;

// T-RUN-21-2
#[test]
fn title_ignores_thinking_block() {
    let mut d = Driver::new(vec![]);
    d.user("Help me plan a trip to Lisbon.");
    d.reply("Gladly. When do you leave?");
    assert!(d.s.running(), "the title step runs");
    d.reply("<think>about it</think> Trip to Lisbon");
    let title = d.last_of(|e| match e {
        Event::Title(t) => Some(t.clone()),
        _ => None,
    });
    let title = title.expect("a title");
    assert_eq!(title.title, "Trip to Lisbon");
    assert_eq!(title.source, TitleSource::Model);
    d.check();
}
