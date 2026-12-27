// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Retries that wait: a transient model error asks the host for a wake,
//! and the request goes again only when the wake comes.

mod common;
use common::*;
use harness_core::*;
use harness_log::ModelEvent;
use harness_loop::*;

fn attempts(d: &Driver) -> Vec<Attempt> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::Attempt(a) => Some(a.clone()),
        _ => None,
    });
    all.collect()
}

fn turn_end(d: &Driver) -> TurnEnd {
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    end.expect("the turn ended")
}

fn requests(outs: &[Output]) -> usize {
    let n = outs.iter().filter(|o| matches!(o, Output::Request { .. }));
    n.count()
}

/// A turn whose reply streams, then fails with `err` at `T0 + at`.
fn failed_at(at: Millis, err: ErrorInfo) -> (Driver, Vec<Output>) {
    let mut d = Driver::new(vec![]);
    d.user("Hi");
    d.model(ModelEvent::Text("Hel".into()));
    // `send` moves the clock 100 ms on.
    d.now = T0 + at - 100;
    let outs = d.model_error(err);
    (d, outs)
}

#[test]
fn transient_error_waits_then_retries() {
    let err = ErrorInfo::transient("model.overloaded", "Busy, try again.");
    let (mut d, outs) = failed_at(10_000, err);
    let a = attempts(&d);
    assert_eq!(a.len(), 1);
    assert!(a[0].will_retry);
    assert!(outs.contains(&Output::Wake { at: T0 + 10_500 }), "{outs:?}");
    assert_eq!(requests(&outs), 0, "no request while waiting");
    let early = d.tick_at(T0 + 10_400);
    assert!(early.is_empty(), "{early:?}");
    let woken = d.tick_at(T0 + 10_500);
    assert_eq!(requests(&woken), 1, "{woken:?}");
    assert_eq!(d.requests.len(), 2);
    assert_eq!(d.requests[0].0, d.requests[1].0, "same step");
    assert_eq!(d.requests[0].1.bytes(), d.requests[1].1.bytes());
    // The second retry waits twice as long.
    let err = ErrorInfo::transient("model.overloaded", "Busy, try again.");
    let outs = d.model_error(err);
    assert!(outs.contains(&Output::Wake { at: T0 + 11_600 }), "{outs:?}");
    d.wait_out();
    d.reply("Hello!");
    assert_eq!(turn_end(&d).stop, TurnStop::Done);
    assert_eq!(texts(&d.history()), ["Hi", "Hello!"]);
    d.check();
}

#[test]
fn retry_after_over_cap_ends_retrying() {
    let err = ErrorInfo::transient("model.rate_limited", "Slow down.").retry_after(60_000);
    let (d, outs) = failed_at(10_000, err);
    let a = attempts(&d);
    assert_eq!(a.len(), 1);
    assert!(!a[0].will_retry);
    assert!(d.wakes().is_empty());
    assert_eq!(requests(&outs), 0);
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Failed);
    assert_eq!(end.error.unwrap().code, "model.rate_limited");
    // A wait the server asked for within the cap is the wait.
    let err = ErrorInfo::transient("model.rate_limited", "Slow down.").retry_after(3_000);
    let (_, outs) = failed_at(10_000, err);
    assert!(outs.contains(&Output::Wake { at: T0 + 13_000 }), "{outs:?}");
    d.check();
}

#[test]
fn cancel_during_wait_sends_nothing() {
    let err = ErrorInfo::transient("model.overloaded", "Busy, try again.");
    let (mut d, _) = failed_at(10_000, err);
    assert_eq!(d.wakes(), [T0 + 10_500]);
    d.now = T0 + 10_100;
    let outs = d.send(Input::Cancel);
    let cancels = outs
        .iter()
        .filter(|o| matches!(o, Output::CancelRequest(_)));
    assert_eq!(cancels.count(), 0, "nothing is in flight");
    assert_eq!(turn_end(&d).stop, TurnStop::Cancelled);
    let outs = d.tick_at(T0 + 10_500);
    assert_eq!(requests(&outs), 0, "{outs:?}");
    assert_eq!(d.requests.len(), 1);
    // A model event for the step that waited is dropped.
    let len = d.own().len();
    d.model(ModelEvent::Text("late".into()));
    assert_eq!(d.own().len(), len);
    let tail: Vec<String> = d.types().into_iter().rev().take(3).collect();
    assert_eq!(tail, ["turn.end", "step.end", "attempt"]);
    d.check();
}

#[test]
fn zero_wait_sends_at_once() {
    let err = ErrorInfo::transient("model.rate_limited", "Again.").retry_after(0);
    let (mut d, outs) = failed_at(10_000, err);
    assert_eq!(requests(&outs), 1, "{outs:?}");
    assert!(d.wakes().is_empty());
    d.reply("Hello!");
    assert_eq!(turn_end(&d).stop, TurnStop::Done);
    d.check();
}

#[test]
fn title_step_is_not_retried() {
    let mut d = Driver::new(vec![]);
    d.user("Plan a picnic for Saturday.");
    d.reply("Here is a plan.");
    assert_eq!(d.requests.len(), 2, "the title step asked");
    let outs = d.model_error(ErrorInfo::transient("model.overloaded", "Busy."));
    assert_eq!(requests(&outs), 0);
    assert!(d.wakes().is_empty());
    let a = attempts(&d);
    assert!(!a.last().unwrap().will_retry);
    let title = d.last_of(|e| match e {
        Event::Title(t) => Some(t.source.clone()),
        _ => None,
    });
    assert_eq!(title, Some(TitleSource::Heuristic));
    assert!(!d.s.running());
    d.check();
}

/// The time a retry waits is time of the turn: past the wall limit the
/// retried reply is the turn's last.
#[test]
fn waiting_counts_toward_the_wall_limit() {
    let now = spec("now", ToolKind::Engine, &[], Concurrency::Parallel);
    let mut cfg = Config::new(preset("test"), None, vec![now]);
    cfg.limits.wall_ms = Some(9_000);
    let mut d = Driver::with(cfg);
    d.user("What time is it?");
    d.model_error(ErrorInfo::transient("model.overloaded", "Busy.").retry_after(9_000));
    d.wait_out();
    d.call_tools(&[("now", "{}")]);
    d.tool_ok(&CallId::from("cal_0001"), "10:00");
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Budget);
    assert_eq!(end.budget.unwrap().kind, BudgetKind::WallTime);
    d.check();
}

#[test]
fn a_request_that_timed_out_is_tried_again_once() {
    // #181: a model that accepts the request and says nothing.
    let timeout = || ErrorInfo::transient("model.timeout", "The model stopped answering.");
    let (mut d, outs) = failed_at(10_000, timeout());
    assert!(attempts(&d)[0].will_retry);
    assert!(outs.contains(&Output::Wake { at: T0 + 10_500 }), "{outs:?}");
    d.wait_out();
    let outs = d.model_error(timeout());
    let a = attempts(&d);
    assert_eq!(a.len(), 2);
    assert!(!a[1].will_retry, "{a:?}");
    let waits = outs.iter().filter(|o| matches!(o, Output::Wake { .. }));
    assert_eq!(waits.count(), 0, "{outs:?}");
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Failed);
    let error = end.error.unwrap();
    assert_eq!(error.code, "model.timeout");
    assert!(error.transient, "the person may still try again");
    d.check();
}
