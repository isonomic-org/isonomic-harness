// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Messages sent while a turn runs: they wait in order, up to a limit,
//! outside the log and outside the running turn's requests.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;

fn driver() -> Driver {
    let mut d = Driver::new(vec![spec(
        "look",
        ToolKind::Engine,
        &[],
        Concurrency::Parallel,
    )]);
    d.send(Input::Rename("Named".into()));
    d
}

/// The text of every `user` event, in log order.
fn said(d: &Driver) -> Vec<String> {
    let own = d.own();
    let texts = own.iter().filter_map(|e| match &e.event {
        Event::User(u) => match &u.content[..] {
            [Block::Text { text }] => Some(text.clone()),
            other => panic!("{other:?}"),
        },
        _ => None,
    });
    texts.collect()
}

fn stops(d: &Driver) -> Vec<TurnStop> {
    let own = d.own();
    let ends = own.iter().filter_map(|e| match &e.event {
        Event::TurnEnd(t) => Some(t.stop.clone()),
        _ => None,
    });
    ends.collect()
}

#[test]
fn queued_messages_run_in_order() {
    let mut d = driver();
    d.user("One");
    let len = d.types().len();
    assert!(d.user("Two").is_empty(), "it waits");
    d.user("Three");
    assert_eq!(
        d.types().len(),
        len,
        "nothing is logged until it is claimed"
    );
    d.call_tools(&[("look", "{}")]);
    let call = d.runs.last().unwrap().0.call.clone();
    d.tool_ok(&call, "Seen.");
    let running = texts(&d.last_request().messages);
    assert!(!running.contains(&"Two".to_owned()), "{running:?}");
    d.reply("Done one.");
    assert_eq!(said(&d), ["One", "Two"]);
    d.reply("Done two.");
    assert_eq!(said(&d), ["One", "Two", "Three"]);
    d.reply("Done three.");
    assert!(!d.s.running());
    assert_eq!(stops(&d), vec![TurnStop::Done; 3]);
    d.check();
}

#[test]
fn queue_is_capped_at_sixteen() {
    let mut d = driver();
    d.user("0");
    let len = d.types().len();
    for i in 1..=runtime::INBOX_MAX {
        assert!(d.user(&i.to_string()).is_empty(), "message {i} waits");
    }
    for _ in 0..2 {
        assert_eq!(d.user("late"), [Output::Refused(Refusal::Busy)]);
    }
    assert_eq!(d.types().len(), len);
    // One claimed makes room for one.
    d.reply("Done.");
    assert!(d.user("17").is_empty());
    assert_eq!(d.user("late"), [Output::Refused(Refusal::Busy)]);
    while d.s.running() {
        d.reply("Done.");
    }
    let want: Vec<String> = (0..=17).map(|i| i.to_string()).collect();
    assert_eq!(said(&d), want);
    d.check();
}

#[test]
fn cancel_keeps_queue() {
    let mut d = driver();
    d.user("One");
    d.user("Two");
    d.user("Three");
    d.send(Input::Cancel);
    assert!(d.s.running(), "the next message starts");
    assert_eq!(said(&d), ["One", "Two"]);
    d.send(Input::Cancel);
    d.reply("Done three.");
    assert_eq!(said(&d), ["One", "Two", "Three"]);
    assert_eq!(
        stops(&d),
        [TurnStop::Cancelled, TurnStop::Cancelled, TurnStop::Done]
    );
    d.check();
}
