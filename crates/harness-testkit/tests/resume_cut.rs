// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a session loaded from its log plans next equals what it planned
//! before it was stopped.

use harness_compact::guard::strikes;
use harness_compact::{plan, plan_view, Config, Plan, Probe};
use harness_core::*;
use harness_log::view::{HistoryView, ViewOptions};
use harness_testkit::fixtures;

/// The `test` preset's compaction on the standard profile.
fn config(bias: u64) -> Config {
    Config {
        budget_tokens: 2_000,
        trim_over_bytes: 1_024,
        head_bytes: 256,
        tail_bytes: 128,
        summaries: true,
        keep_turns: 1,
        context_tokens: Some(32_768),
        reply_tokens: 256,
        low_water: 1_400,
        keep_user_tokens: 2_000,
        force: false,
        window_percent: 100,
        bias,
    }
}

#[test]
fn summary_guard_survives_restart() {
    let f = fixtures::summary_prefix();
    let events = f.events;
    // The view as the running session kept it, event by event.
    let mut live = HistoryView::new(events[0].session.clone(), ViewOptions::default());
    for e in &events {
        live.apply(e);
    }
    // The session loaded again from its log.
    let loaded = HistoryView::from_log(&events, ViewOptions::default()).unwrap();
    assert_eq!(strikes(&events), 2);
    assert_eq!(live.summary_strikes(), 2);
    assert_eq!(loaded.summary_strikes(), 2);
    // The next turn's first reply step.
    let last = events.last().unwrap();
    let mut next = events.clone();
    next.push(SessionEvent {
        seq: last.seq + 1,
        turn: Some(TurnId::from("trn_next")),
        step: None,
        event: Event::TurnStart(TurnStart {
            cause: Cause::User,
            wake: None,
            capture: None,
            fresh: false,
        }),
        ..last.clone()
    });
    next.push(SessionEvent {
        seq: last.seq + 2,
        turn: Some(TurnId::from("trn_next")),
        step: None,
        event: Event::User(User {
            content: vec![Block::text("One more thing.")],
        }),
        ..last.clone()
    });
    for e in &next[events.len()..] {
        live.apply(e);
    }
    let loaded = HistoryView::from_log(&next, ViewOptions::default()).unwrap();
    let start = StepStart {
        purpose: Purpose::Reply,
        memory_policy: None,
        model: "test:scripted".into(),
        params: Params {
            max_output_tokens: 256,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        tools: None,
        vision: false,
    };
    let probe = Probe {
        rate: Default::default(),
        session: last.session.clone(),
        turn: TurnId::from("trn_next"),
        start,
    };
    let bias = loaded.bias(&probe.turn, &probe.start);
    assert_eq!(live.bias(&probe.turn, &probe.start), bias);
    let before = plan_view(&live, &probe, &config(bias));
    let after = plan_view(&loaded, &probe, &config(bias));
    assert_eq!(after, before);
    assert_eq!(plan(&next, &probe, &config(bias)), after);
    assert!(!matches!(after, Plan::Summarize { .. }), "{after:?}");
    // Over the budget all the same: only the guard keeps the summary off.
    let tokens = match &after {
        Plan::Fits { tokens } => *tokens,
        other => panic!("{other:?}"),
    };
    assert!(tokens > 2_000, "{tokens}");
}

#[test]
fn overflow_count_survives_restart() {
    let events = fixtures::retry_overflow().events;
    let mut live = HistoryView::new(events[0].session.clone(), ViewOptions::default());
    for (n, e) in events.iter().enumerate() {
        live.apply(e);
        assert_eq!(
            live.overflows(),
            harness_log::view::overflows(&events[..=n])
        );
    }
    let loaded = HistoryView::from_log(&events, ViewOptions::default()).unwrap();
    assert_eq!((live.overflows(), loaded.overflows()), (2, 2));
    // The window it plans on: 70 percent of what it was.
    let shrunk = Config {
        window_percent: 70,
        ..config(0)
    };
    assert_eq!(shrunk.window(), Some((32_768 - 256) * 70 / 100));
}
