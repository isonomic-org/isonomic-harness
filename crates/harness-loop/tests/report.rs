// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Context reports: how full the model's context is, before each request,
//! after each reply and after each compaction.

mod common;
use common::*;
use harness_core::*;
use harness_log::tokens::{system_twelfths, to_tokens, tool_twelfths, Rate};
use harness_loop::*;
use harness_preset::SummaryMode;

fn cfg(context: Option<u64>) -> Config {
    let mut p = preset("chat");
    p.display.enabled = false;
    p.compaction.summaries = SummaryMode::Off;
    let lookup = spec("lookup", ToolKind::Engine, &[], Concurrency::Serial);
    let cfg = Config::new(p, None, vec![lookup]);
    match context {
        Some(c) => cfg.with_context(c),
        None => cfg,
    }
}

/// Every report's shares add up.
fn sums(d: &Driver) {
    for r in d.contexts() {
        assert_eq!(r.system + r.tools + r.messages, r.used, "{r:?}");
    }
}

#[test]
fn context_report_sums_to_used() {
    let mut d = Driver::with(cfg(Some(8_192)));
    d.user(&"word ".repeat(1_500));
    let (step, request) = d.requests[0].clone();
    let rate = Rate::default();
    let tools = request.tools.iter().map(|t| tool_twelfths(t, rate)).sum();
    let system = to_tokens(system_twelfths(&request.system, rate));
    let (tools, used) = (to_tokens(tools), request.estimate_tokens());
    let budget = d.s.view().map(|_| 6_092).unwrap();
    let want = ContextReport {
        session: d.s.id().clone(),
        kind: ContextKind::Step,
        step: Some(step.clone()),
        used,
        window: Some(7_168),
        budget,
        system,
        tools,
        messages: used - system - tools,
        input_tokens: None,
        cached_tokens: None,
        before: None,
        after: None,
    };
    assert!(system > 0 && tools > 0 && want.messages > 2_000);
    assert_eq!(d.contexts(), std::slice::from_ref(&want));
    // It comes after the step's start and before its request.
    let at = |f: &dyn Fn(&Output) -> bool| d.outs.iter().position(f).unwrap();
    let start = at(&|o| matches!(o, Output::Event(e) if matches!(e.event, Event::StepStart(_))));
    let report = at(&|o| matches!(o, Output::Report(Report::Context(_))));
    let asked = at(&|o| matches!(o, Output::Request { .. }));
    assert!(start < report && report < asked);

    // The reply done: what the server counted, and the next request's size.
    d.model(harness_log::ModelEvent::Text("Many words.".into()));
    d.model(harness_log::ModelEvent::Done {
        stop: harness_log::ModelStop::End,
        usage: Usage {
            input_tokens: used + 50,
            output_tokens: 4,
            cached_tokens: 30,
            ..Usage::default()
        },
    });
    let done = d.contexts()[1].clone();
    assert_eq!((done.kind, done.step), (ContextKind::Reply, Some(step)));
    assert_eq!(
        (done.input_tokens, done.cached_tokens),
        (Some(used + 50), Some(30))
    );
    assert!(done.used > used, "the reply is part of the next one");
    // A title step has no report.
    if d.s.running() {
        d.reply("Words");
    }
    assert_eq!(d.contexts().len(), 2);
    sums(&d);
    d.check();
}

#[test]
fn report_without_window() {
    let mut d = Driver::with(cfg(None));
    d.user("Hello.");
    let r = d.contexts()[0].clone();
    assert_eq!((r.window, r.budget), (None, 24_000));
    // A reply that reports no usage says so.
    d.model(harness_log::ModelEvent::Text("Hi.".into()));
    d.model(harness_log::ModelEvent::Done {
        stop: harness_log::ModelStop::End,
        usage: Usage::default(),
    });
    let r = d.contexts()[1].clone();
    assert_eq!((r.input_tokens, r.cached_tokens), (None, None));
    sums(&d);
}

/// A compaction reports the numbers of its event, before the step's own.
#[test]
fn a_compaction_is_reported_with_its_numbers() {
    let mut d = Driver::with(cfg(Some(8_192)));
    for i in 0..4 {
        d.user("Look it up.");
        d.call_tools(&[("lookup", r#"{"q":"x"}"#)]);
        let call = d.runs.last().unwrap().0.call.clone();
        d.tool_ok(&call, &format!("{i} {}", "word ".repeat(1_100)));
        d.reply("Found.");
        if d.s.running() {
            d.reply("Lookups");
        }
    }
    d.user("And again?");
    let own = d.own();
    let compacted: Vec<&Compacted> = own
        .iter()
        .filter_map(|e| match &e.event {
            Event::Compacted(c) => Some(c),
            _ => None,
        })
        .collect();
    let reports = d.contexts();
    let said: Vec<&ContextReport> = (reports.iter())
        .filter(|r| r.kind == ContextKind::Compaction)
        .collect();
    assert!(!said.is_empty());
    assert_eq!(said.len(), compacted.len());
    for (r, c) in said.iter().zip(compacted) {
        assert_eq!(r.step, None);
        assert_eq!(r.before, Some(c.tokens_before));
        assert_eq!(r.after, Some(c.tokens_after));
        assert_eq!(r.used, c.tokens_after);
    }
    let first = reports
        .iter()
        .position(|r| r.kind == ContextKind::Compaction)
        .unwrap();
    let next = &reports[first + 1];
    assert_eq!(
        (next.kind, next.used),
        (ContextKind::Step, reports[first].used)
    );
    sums(&d);
    d.check();
}
