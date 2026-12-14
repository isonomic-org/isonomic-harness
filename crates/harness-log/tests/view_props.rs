// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Properties of the view over generated logs: every request it builds
//! equals the one rebuilt from the log alone.

use harness_core::*;
use harness_log::history::request_for;
use harness_log::model::{Message, Part, Role};
use harness_log::view::{HistoryView, ViewOptions};
use harness_testkit::gen::{log, Shape};

const CASES: u64 = 200;

/// Every reply step of `events`, with the index of its `step.start`.
fn reply_starts(events: &[SessionEvent]) -> Vec<(usize, StepId)> {
    let starts = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match &e.event {
            Event::StepStart(s) if s.purpose == Purpose::Reply => Some((i, e.step.clone()?)),
            _ => None,
        });
    starts.collect()
}

// T-RUN-02-1
#[test]
fn view_request_equals_oracle() {
    for seed in 1..=CASES {
        let events = log(seed, &Shape::default());
        let starts = reply_starts(&events);
        let mut view = HistoryView::new(events[0].session.clone(), ViewOptions::default());
        let mut next = 0;
        for (i, e) in events.iter().enumerate() {
            view.apply(e);
            while next < starts.len() && starts[next].0 == i {
                let step = &starts[next].1;
                let want = request_for(&events[..=i], step).unwrap();
                let got = view.request(step).unwrap();
                // Equal values have equal bytes; the bytes are compared
                // only when the values differ, to say so.
                if got != want {
                    assert_eq!(got.bytes(), want.bytes(), "seed {seed}, step {step}");
                }
                next += 1;
            }
        }
        assert!(!view.damaged(), "seed {seed}");
    }
}

/// Whether `b` is `a` with parts added at its end, or with text added to
/// its last text part: the edit a continued reply makes.
fn extends(a: &Message, b: &Message) -> bool {
    if a.role != b.role || b.content.len() < a.content.len() {
        return false;
    }
    let Some((last, head)) = a.content.split_last() else {
        return true;
    };
    let grown = match (last, &b.content[head.len()]) {
        (Part::Text { text: x }, Part::Text { text: y }) => y.starts_with(x.as_str()),
        (x, y) => x == y,
    };
    head == &b.content[..head.len()] && grown
}

// T-RUN-07-1
#[test]
fn requests_extend_previous_without_compaction() {
    let shape = Shape {
        turns: 8,
        compactions: 0,
        rejected: false,
        memory: false,
        tool_changes: false,
        ..Shape::default()
    };
    let mut pairs = 0;
    for seed in 1..=CASES {
        let events = log(seed, &shape);
        let starts = reply_starts(&events);
        if !(2..=20).contains(&starts.len()) {
            continue;
        }
        let mut view = HistoryView::new(events[0].session.clone(), ViewOptions::default());
        let mut requests = Vec::new();
        let mut next = 0;
        for (i, e) in events.iter().enumerate() {
            view.apply(e);
            while next < starts.len() && starts[next].0 == i {
                requests.push(view.request(&starts[next].1).unwrap());
                next += 1;
            }
        }
        for (k, w) in requests.windows(2).enumerate() {
            let (a, b) = (&w[0], &w[1]);
            let at = format!("seed {seed}, requests {k} and {}", k + 1);
            assert_eq!(a.system, b.system, "{at}");
            assert_eq!(a.tools, b.tools, "{at}");
            let n = a.messages.len();
            assert!(b.messages.len() >= n, "{at}");
            let same = n == 0 || a.messages[..n - 1] == b.messages[..n - 1];
            let last_ok = n == 0 || a.messages[n - 1] == b.messages[n - 1] || {
                // Only a request that continues a cut reply may see that
                // reply grow afterwards.
                a.prefill && extends(&a.messages[n - 1], &b.messages[n - 1])
            };
            assert!(same && last_ok, "{at}");
            pairs += 1;
        }
    }
    assert!(pairs > 200, "{pairs} pairs compared");
}

// T-RUN-14-3
#[test]
fn calls_and_results_stay_paired() {
    let shape = Shape {
        turns: 10,
        compactions: 3,
        ..Shape::default()
    };
    let mut summaries = 0;
    for seed in 1..=CASES {
        let events = log(seed, &shape);
        summaries += events
            .iter()
            .filter(|e| matches!(&e.event, Event::Compacted(c) if c.summary.is_some()))
            .count();
        for (i, step) in reply_starts(&events) {
            let req = request_for(&events[..=i], &step).unwrap();
            let mut calls: Vec<&CallId> = Vec::new();
            let mut results: Vec<&CallId> = Vec::new();
            for p in req.messages.iter().flat_map(|m| &m.content) {
                match p {
                    Part::ToolCall { call, .. } => calls.push(call),
                    Part::ToolResult { call, .. } => {
                        let at = format!("seed {seed}, step {step}: result {call}");
                        assert!(calls.contains(&call), "{at} has no call before it");
                        assert!(!results.contains(&call), "{at} twice");
                        results.push(call);
                    }
                    _ => {}
                }
            }
            // A call of the open step may still wait for its result.
            let open = req
                .messages
                .last()
                .is_some_and(|m| m.role == Role::Assistant);
            for c in calls {
                let at = format!("seed {seed}, step {step}: call {c}");
                assert!(results.contains(&c) || open, "{at} has no result");
            }
        }
    }
    assert!(summaries > 50, "{summaries} summaries");
}

// T-RUN-21-1
#[test]
fn no_request_holds_reasoning() {
    let mut reasoned = 0;
    for seed in 1..=CASES {
        let mut events = log(seed, &Shape::default());
        // Each reasoning block gets a text no other part holds.
        for e in &mut events {
            if let Event::Assistant(a) = &mut e.event {
                for b in &mut a.content {
                    if let Block::Reasoning { text, .. } = b {
                        *text = format!("hidden-reasoning-{}", e.seq);
                        reasoned += 1;
                    }
                }
            }
        }
        for (i, step) in reply_starts(&events) {
            let request = request_for(&events[..=i], &step).unwrap();
            let bytes = String::from_utf8(request.bytes()).unwrap();
            assert!(
                !bytes.contains("hidden-reasoning"),
                "seed {seed}, step {step}"
            );
            assert!(
                !bytes.contains(r#""type":"reasoning""#),
                "seed {seed}, step {step}"
            );
        }
    }
    assert!(reasoned > 0, "the logs hold reasoning");
}
