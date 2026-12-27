// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The width of a parallel batch, and a cancel that leaves exactly one
//! result per call, started or not.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;

fn results(d: &Driver) -> Vec<ToolResult> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    all.collect()
}

/// Calls handed to the host and not answered yet.
fn running(d: &Driver) -> Vec<CallId> {
    let done: Vec<CallId> = results(d).into_iter().map(|r| r.call).collect();
    let open = d.runs.iter().map(|(c, _)| c.call.clone());
    open.filter(|c| !done.contains(c)).collect()
}

fn tools() -> Vec<ToolSpec> {
    let p = spec("look", ToolKind::Engine, &[], Concurrency::Parallel);
    let s = spec("note", ToolKind::Engine, &[], Concurrency::Serial);
    vec![p, s]
}

// T-TLS-10-2
#[test]
fn parallel_batch_respects_width() {
    let mut cfg = Config::new(preset("test"), None, tools());
    cfg.width = 2;
    let mut d = Driver::with(cfg);
    d.user("Look six times.");
    let calls: Vec<(&str, String)> = (0..6).map(|i| ("look", format!("{{\"n\":{i}}}"))).collect();
    let calls: Vec<(&str, &str)> = calls.iter().map(|(t, i)| (*t, i.as_str())).collect();
    d.call_tools(&calls);
    let mut most = 0;
    while let Some(call) = running(&d).first().cloned() {
        most = most.max(running(&d).len());
        d.tool_ok(&call, "seen");
    }
    assert_eq!(most, 2);
    assert_eq!(results(&d).len(), 6);
    let order: Vec<CallId> = d.runs.iter().map(|(c, _)| c.call.clone()).collect();
    let logged: Vec<CallId> = d
        .own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolCall(c) => Some(c.call.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(order, logged, "calls start in model order");
}

// T-TLS-10-3
#[test]
fn cancel_leaves_one_result_per_call() {
    for answered in 0..=5 {
        let mut cfg = Config::new(preset("test"), None, tools());
        cfg.width = 2;
        let mut d = Driver::with(cfg);
        d.user("Work.");
        let one = r#"{"n":1}"#;
        d.call_tools(&[
            ("look", one),
            ("look", r#"{"n":2}"#),
            ("note", r#"{"n":3}"#),
            ("look", r#"{"n":4}"#),
            ("look", r#"{"n":5}"#),
        ]);
        for _ in 0..answered {
            let Some(call) = running(&d).first().cloned() else {
                break;
            };
            d.tool_ok(&call, "ok");
        }
        d.send(Input::Cancel);
        let r = results(&d);
        assert_eq!(r.len(), 5, "after {answered} results");
        let started: Vec<CallId> = d.runs.iter().map(|(c, _)| c.call.clone()).collect();
        for x in &r {
            if !started.contains(&x.call) {
                assert_eq!(x.outcome, ToolOutcome::Cancelled, "{x:?}");
            }
        }
    }
}
