// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Older views of a page go first: a compaction trims them to their
//! head before anything else, and nothing while the request fits.

use harness_compact::*;
use harness_core::*;
use harness_testkit::fixtures::browser_views;

/// The fixture's log before its last reply step, and the probe for it.
fn before_reply() -> (Vec<SessionEvent>, Probe) {
    let events = browser_views().events;
    let starts: Vec<usize> = (0..events.len())
        .filter(|&i| matches!(events[i].event, Event::StepStart(_)))
        .collect();
    assert_eq!(starts.len(), 7, "seven steps");
    let at = starts[6];
    let Event::StepStart(start) = events[at].event.clone() else {
        unreachable!()
    };
    let probe = Probe {
        session: events[at].session.clone(),
        turn: events[at].turn.clone().unwrap(),
        start,
        rate: Default::default(),
    };
    (events[..at].to_vec(), probe)
}

fn cfg(budget: u64) -> Config {
    Config {
        budget_tokens: budget,
        trim_over_bytes: 2_000,
        head_bytes: 400,
        tail_bytes: 200,
        summaries: false,
        keep_turns: 1,
        context_tokens: None,
        reply_tokens: 0,
        low_water: budget * 7 / 10,
        keep_user_tokens: 4_000,
        force: false,
        window_percent: 100,
        bias: 0,
    }
}

fn body_len(events: &[SessionEvent], call: &str) -> usize {
    events
        .iter()
        .find_map(|e| match &e.event {
            Event::ToolResult(r) if r.call.as_str() == call => match &r.content[..] {
                [Block::Text { text }] => Some(text.len()),
                _ => None,
            },
            _ => None,
        })
        .expect("the result")
}

#[test]
fn the_older_views_are_the_ones_a_later_view_replaced() {
    let (events, _) = before_reply();
    let older = older_page_views(&events);
    // The open of p1 and its reads at steps 2 and 4; p2's open.
    let ids: Vec<&str> = older.iter().map(CallId::as_str).collect();
    assert_eq!(ids, ["cal_0001", "cal_0002", "cal_0003", "cal_0004"]);
}

// T-WEB-19-3
#[test]
fn older_page_views_are_trimmed_first() {
    let (events, probe) = before_reply();
    let before = estimate(&events, &probe, None);
    let Plan::Compact(c) = plan(&events, &probe, &cfg(before - 500)) else {
        panic!("a compaction")
    };
    let trimmed: Vec<(&str, u64, u64)> = c
        .trimmed
        .iter()
        .map(|t| (t.call.as_str(), t.head_bytes, t.tail_bytes))
        .collect();
    assert_eq!(
        trimmed,
        [
            ("cal_0002", PAGE_HEAD_BYTES, 0),
            ("cal_0004", PAGE_HEAD_BYTES, 0)
        ]
    );
    assert_eq!(PAGE_HEAD_BYTES, 160);
    assert!(c.tokens_after <= before - 500);
}

// T-WEB-19-4
#[test]
fn nothing_is_trimmed_while_the_request_fits() {
    let (events, probe) = before_reply();
    let before = estimate(&events, &probe, None);
    let planned = plan(&events, &probe, &cfg(before + 100));
    assert_eq!(planned, Plan::Fits { tokens: before });
    for call in ["cal_0002", "cal_0004"] {
        assert_eq!(body_len(&events, call), 1_500);
    }
}
