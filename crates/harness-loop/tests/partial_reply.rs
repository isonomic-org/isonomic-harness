// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A reply is saved while it streams, every `PARTIAL_SAVE_MS` by the
//! session's clock. When the engine dies mid-reply (the session is dropped
//! and resumed from its log alone), the turn keeps what was saved, sealed
//! as `interrupted`, never as stopped by the person.

mod common;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop, Role};
use harness_loop::*;

/// Stream `parts` one every `gap` ms.
fn stream(d: &mut Driver, parts: &[&str], gap: u64) {
    for p in parts {
        d.advance(gap);
        d.model(ModelEvent::Text((*p).into()));
    }
}

fn partials(d: &Driver) -> Vec<AssistantPartial> {
    let own = d.own().into_iter().filter_map(|e| match &e.event {
        Event::AssistantPartial(p) => Some(p.clone()),
        _ => None,
    });
    own.collect()
}

fn assistants(d: &Driver) -> Vec<Assistant> {
    let own = d.own().into_iter().filter_map(|e| match &e.event {
        Event::Assistant(a) => Some(a.clone()),
        _ => None,
    });
    own.collect()
}

/// The engine is killed: nothing but the log survives, and a new session
/// resumes from it.
fn kill_and_reload(d: Driver) -> Driver {
    let events = d.s.events().to_vec();
    let mut cfg = Config::new(preset("test"), None, vec![]);
    cfg.profile = Some(Profile::Standard);
    let now = d.now + 60_000;
    let (s, outs) = Session::resume(cfg, SessionId::from("ses_0001"), events, now);
    assert!(
        !outs.iter().any(|o| matches!(o, Output::Request { .. })),
        "recovery starts no work: {outs:?}"
    );
    Driver {
        s,
        now,
        requests: d.requests,
        runs: Vec::new(),
        outs,
    }
}

#[test]
fn a_streaming_reply_is_saved_every_few_seconds_and_the_reply_replaces_it() {
    let mut d = Driver::new(vec![]);
    d.user("Count to ten.");
    // Each part arrives 1 s after the one before (plus `send`'s 100 ms).
    stream(
        &mut d,
        &["1, ", "2, ", "3, ", "4, ", "5, ", "6, ", "7"],
        900,
    );
    let saved = partials(&d);
    assert_eq!(saved.len(), 2, "{saved:?}");
    let mut so_far = Vec::new();
    for p in &saved {
        extend_reply(&mut so_far, &p.content);
    }
    // What showed: the white space at the end waits for what follows.
    assert_eq!(so_far, [Block::text("1, 2, 3, 4, 5, 6,")]);
    d.done(ModelStop::End);
    let reply = assistants(&d);
    assert_eq!(reply[0].content, [Block::text("1, 2, 3, 4, 5, 6, 7")]);
    assert_eq!(reply[0].stop, StopReason::End);
    // The saves are never model history.
    assert_eq!(
        texts(&d.history()),
        ["Count to ten.", "1, 2, 3, 4, 5, 6, 7"]
    );
    d.check();
}

#[test]
fn a_quick_reply_writes_no_save() {
    let mut d = Driver::new(vec![]);
    d.user("Hi");
    stream(&mut d, &["Hel", "lo", "!"], 500);
    d.done(ModelStop::End);
    assert!(partials(&d).is_empty());
    let header = LogHeader::for_events(d.s.events());
    assert_eq!(header.revision, 1, "a log with no save keeps its revision");
}

#[test]
fn a_reply_cut_by_a_kill_keeps_what_was_saved_and_reads_as_cut_off() {
    let mut d = Driver::new(vec![]);
    d.user("Count to forty.");
    stream(&mut d, &["1, 2, 3, ", "4, 5, 6, ", "7, 8, 9, "], 1_400);
    assert_eq!(partials(&d).len(), 1);
    // Written after the last save: lost with the engine.
    d.advance(500);
    d.model(ModelEvent::Text("10, 11".into()));
    let step = d.step();

    let mut d = kill_and_reload(d);
    let tail: Vec<String> = d.types().into_iter().rev().take(4).collect();
    assert_eq!(tail, ["turn.end", "step.end", "attempt", "assistant"]);
    let cut = assistants(&d).pop().expect("the cut reply is kept");
    assert_eq!(cut.stop, StopReason::Interrupted);
    assert_eq!(cut.content, [Block::text("1, 2, 3, 4, 5, 6,")]);
    assert_eq!(cut.stream.iter().map(|c| c.1).sum::<u32>(), 17);
    let sealed = d.own().into_iter().rev().find_map(|e| match &e.event {
        Event::Assistant(_) => e.step.clone(),
        _ => None,
    });
    assert_eq!(sealed, Some(step));
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    let end = end.expect("the turn is sealed");
    assert_eq!(end.stop, TurnStop::Interrupted);
    assert_ne!(end.reason.as_deref(), Some("Stopped by the person."));
    assert_eq!(LogHeader::for_events(d.s.events()).revision, 7);
    // The cut reply is history, and continue extends it.
    assert_eq!(
        texts(&d.history()),
        ["Count to forty.", "1, 2, 3, 4, 5, 6,"]
    );
    let outs = d.send(Input::Continue);
    assert!(
        !outs.iter().any(|o| matches!(o, Output::Refused(_))),
        "{outs:?}"
    );
    assert!(d.last_request().prefill);
    assert_eq!(
        d.last_request().messages.last().unwrap().role,
        Role::Assistant
    );
    d.reply(" 7, 8");
    assert_eq!(
        texts(&d.history()).last().unwrap(),
        "1, 2, 3, 4, 5, 6, 7, 8"
    );
}

#[test]
fn a_kill_before_the_first_save_keeps_nothing_as_before() {
    let mut d = Driver::new(vec![]);
    d.user("Hi");
    stream(&mut d, &["Hel", "lo"], 500);
    let d = kill_and_reload(d);
    assert!(assistants(&d).is_empty());
    let tail: Vec<String> = d.types().into_iter().rev().take(3).collect();
    assert_eq!(tail, ["turn.end", "step.end", "attempt"]);
}

#[test]
fn saves_of_a_failed_try_are_not_kept_after_its_retry() {
    let mut d = Driver::new(vec![]);
    d.user("Count.");
    stream(&mut d, &["1, 2, ", "3, 4, ", "5, 6, "], 1_400);
    assert_eq!(partials(&d).len(), 1);
    let err = ErrorInfo::transient("model.overloaded", "Busy, try again.");
    d.model_error(err);
    d.wait_out();
    d.advance(200);
    d.model(ModelEvent::Text("1".into()));
    let d = kill_and_reload(d);
    assert!(
        assistants(&d).is_empty(),
        "the first try's save is replaced"
    );
}

/// Events as JSON without what a run cannot reproduce: times.
fn timeless(events: &[SessionEvent]) -> Vec<serde_json::Value> {
    let strip = |e: &SessionEvent| {
        let mut v = serde_json::to_value(e).unwrap();
        for key in ["at", "duration_ms", "stream"] {
            v.as_object_mut().unwrap().remove(key);
        }
        v
    };
    events.iter().map(strip).collect()
}

#[test]
fn the_reply_cut_fixture_is_what_the_loop_writes() {
    let want = harness_testkit::fixtures::reply_cut().events;
    let context = want.iter().find_map(|e| match &e.event {
        Event::System(s) => s.context.clone(),
        _ => None,
    });
    let say = |d: &mut Driver, text: &str| {
        d.send(Input::User {
            memory: None,
            content: vec![Block::text(text)],
            context: context.clone(),
        });
    };
    let cfg = Config::new(preset("test"), None, vec![]);
    let mut d = Driver::with_profile(cfg, Profile::Intel);
    say(&mut d, "Count to ten.");
    stream(
        &mut d,
        &["1, 2, 3, ", "4, 5, 6, ", "7, 8, 9, ", "10."],
        1_500,
    );
    d.done(ModelStop::End);
    d.advance(30_000);
    say(&mut d, "Now count to forty.");
    stream(&mut d, &["1, 2, 3, ", "4, 5, 6, ", "7, 8, 9, "], 1_500);
    let mut d = kill_and_reload(d);
    d.advance(30_000);
    d.send(Input::Continue);
    d.reply(" 7, 8, 9, 10.");
    let ran = timeless(d.s.events());
    for (n, (want, ran)) in timeless(&want).iter().zip(&ran).enumerate() {
        assert_eq!(ran, want, "event {}", n + 1);
    }
    assert_eq!(ran.len(), want.len());
    d.check();
}
