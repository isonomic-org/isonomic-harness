// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Client calls: an unanswered call times out by its own answer time, and
//! an app that leaves and comes back clears its calls' deadlines.

use harness_core::*;
use harness_tools::ClientCalls;

fn one_call() -> (ClientCalls, AppId) {
    let mut cc = ClientCalls::new();
    let one = AppId::from("one");
    cc.start(
        CallId::from("c1"),
        one.clone(),
        "pick_color".into(),
        Some(60_000),
    );
    (cc, one)
}

// T-TLS-16-1
#[test]
fn client_call_times_out_when_unanswered() {
    let (mut cc, _) = one_call();
    assert!(cc.expired(59_999).is_empty());
    let due = cc.expired(60_000);
    assert_eq!(due.len(), 1);
    let (call, done) = &due[0];
    assert_eq!(call, &CallId::from("c1"));
    assert_eq!(done.outcome, ToolOutcome::Timeout);
    assert_eq!(
        done.error.as_ref().map(|e| e.code.as_str()),
        Some("client.timeout")
    );
    let text = match done.content.first() {
        Some(Block::Text { text }) => text.as_str(),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        text,
        "pick_color got no answer from the app in time. It may or may not have run."
    );
}

// T-TLS-16-2
#[test]
fn client_gone_and_back_clears_the_deadline() {
    let (mut cc, one) = one_call();
    assert_eq!(cc.gone(&one, 10_000, 60_000), vec![CallId::from("c1")]);
    assert_eq!(cc.next_deadline(), Some(70_000));
    assert_eq!(cc.back(&one), vec![CallId::from("c1")]);
    assert_eq!(cc.next_deadline(), None);
    assert!(cc.expired(59_999).is_empty());
}
