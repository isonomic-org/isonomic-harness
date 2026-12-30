// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reuse hints of a request and the comparison with the session's
//! previous reply request: how many leading parts stay equal, the cache
//! key of a session, a fork and a title step, and why a prefix changed.

use harness_core::*;
use harness_log::view::{HistoryView, PrefixReason, ViewOptions};
use harness_log::ModelRequest;
use harness_testkit::tools::{fetch_quote, now, read_note, search_notes};
use harness_testkit::{Ctx, Recorder};

fn interactive_start() -> SessionStart {
    SessionStart {
        depth: 0,
        flags: None,
        memory_off: false,
        outside_frame: false,
        policy: None,
        class: SessionClass::Interactive,
        app: AppId::from("chat"),
        principal: Principal {
            kind: PrincipalKind::User,
            id: None,
        },
        preset: PresetRef {
            id: PresetId::from("test"),
            version: 1,
        },
        parent: None,
        profile: Some(Profile::Standard),
        model: None,
        limits: None,
        components: None,
    }
}

fn four_tools() -> Vec<ToolSpec> {
    vec![read_note(), search_notes(), fetch_quote(), now()]
}

/// A session with its system text and one finished turn.
fn session(r: &mut Recorder) -> Ctx {
    let mut cx = r.session(interactive_start(), "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant. Answer briefly.");
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Hello.");
    r.step(&mut cx, Purpose::Reply, Some(four_tools()));
    r.reply(&mut cx, vec![Block::text("Hi.")], StopReason::End, None);
    r.end_step(&mut cx, StepOutcome::Complete);
    r.end_turn(&mut cx, TurnStop::Done, None);
    cx
}

/// A reply step's `step.start`, applied to `view`, and its request.
fn reply_step(r: &mut Recorder, cx: &mut Ctx, view: &mut HistoryView) -> (StepId, ModelRequest) {
    r.step(cx, Purpose::Reply, None);
    catch_up(r, view);
    let step = cx.step.clone().unwrap();
    let req = view.request(&step).unwrap();
    (step, req)
}

/// Applies every event `view` has not taken yet.
fn catch_up(r: &Recorder, view: &mut HistoryView) {
    let last = view.last_seq();
    for e in r.events.iter().filter(|e| e.seq > last) {
        view.apply(e);
    }
}

fn read_call(r: &mut Recorder, cx: &mut Ctx, n: u32) {
    r.reply(cx, vec![], StopReason::ToolUse, None);
    let call = CallId::new(format!("cal_{n:04}"));
    r.call(
        cx,
        ToolCall {
            call: call.clone(),
            tool: "read_note".into(),
            kind: ToolKind::Engine,
            input: Value::object([("id", Value::from("n1"))]),
            input_raw: None,
            effects: vec![],
            batch: None,
            child: None,
        },
    );
    let result = ToolResult {
        meta: None,
        call,
        outcome: ToolOutcome::Ok,
        content: vec![Block::text("The note says: buy milk.")],
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
    };
    r.result(cx, result, 5);
    r.end_step(cx, StepOutcome::ToolCalls);
}

/// A second turn's first reply request (3 messages), then the next
/// reply request of the same turn after one tool call (5 messages).
fn two_requests() -> (HistoryView, ModelRequest, ModelRequest, StepId) {
    let mut r = Recorder::new();
    let mut cx = session(&mut r);
    let mut view = HistoryView::new(cx.session.clone(), ViewOptions::default());
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Read my note.");
    let (_, first) = reply_step(&mut r, &mut cx, &mut view);
    read_call(&mut r, &mut cx, 1);
    let (step, second) = reply_step(&mut r, &mut cx, &mut view);
    (view, first, second, step)
}

#[test]
fn stable_prefix_counts_equal_parts() {
    let (_, first, second, _) = two_requests();
    assert_eq!((first.tools.len(), first.messages.len()), (4, 3));
    assert_eq!(second.messages.len(), 5);
    assert_eq!(second.hints.stable_prefix, Some(8));
}

#[test]
fn first_request_has_no_stable_prefix() {
    let mut r = Recorder::new();
    let mut cx = r.session(interactive_start(), "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant.");
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Hello.");
    let mut view = HistoryView::new(cx.session.clone(), ViewOptions::default());
    r.step(&mut cx, Purpose::Reply, Some(four_tools()));
    catch_up(&r, &mut view);
    let req = view.request(cx.step.as_ref().unwrap()).unwrap();
    assert_eq!(req.hints.stable_prefix, None);
    assert_eq!(req.hints.cache_key.as_deref(), Some(cx.session.as_str()));
    assert!(view.last_report().is_none());
    let bytes = String::from_utf8(req.bytes()).unwrap();
    assert!(!bytes.contains("stable_prefix"), "{bytes}");
    assert!(!bytes.contains("cache_key"), "{bytes}");
    assert!(!bytes.contains("null"), "{bytes}");
}

#[test]
fn fork_and_title_cache_keys() {
    let mut r = Recorder::new();
    let mut s1 = session(&mut r);
    let at_seq = r.events.last().unwrap().seq;
    r.title_step(&mut s1, "A test chat");
    let mut parent = HistoryView::new(s1.session.clone(), ViewOptions::default());
    let mut title = None;
    for e in &r.events {
        parent.apply(e);
        if let (Event::StepStart(s), Some(step)) = (&e.event, &e.step) {
            if s.purpose == Purpose::Title {
                title = Some(parent.request(step).unwrap());
            }
        }
    }
    let title = title.expect("a title request");
    assert_eq!(title.hints.cache_key.as_deref(), Some("ses_0001:title"));
    assert_eq!(title.hints.stable_prefix, None);

    let shared: Vec<SessionEvent> = r
        .events
        .iter()
        .filter(|e| e.seq <= at_seq)
        .cloned()
        .collect();
    let mut f1 = r.session(interactive_start(), "local:small");
    let forked = Forked {
        from: s1.session.clone(),
        at_seq,
        after_turn: s1.turn.clone(),
        reason: ForkReason::Regenerate,
    };
    r.emit(&f1, Event::Forked(forked));
    r.turn(&mut f1, Cause::User, None);
    r.user(&mut f1, "Hello again.");
    r.step(&mut f1, Purpose::Reply, None);
    let own = r.events.iter().filter(|e| e.session == f1.session).cloned();
    let resolved: Vec<SessionEvent> = shared.into_iter().chain(own).collect();
    let mut view = HistoryView::new(f1.session.clone(), ViewOptions::default());
    for e in &resolved {
        view.apply(e);
    }
    let req = view.request(f1.step.as_ref().unwrap()).unwrap();
    assert!(!view.compacted_here());
    assert_eq!(req.hints.cache_key.as_deref(), Some("ses_0001"));
    assert_eq!(
        view.cache_key(&Purpose::Title, "local:tiny"),
        "ses_0002:title"
    );
}

#[test]
fn prefix_report_names_compaction() {
    let mut r = Recorder::new();
    let mut cx = session(&mut r);
    let mut view = HistoryView::new(cx.session.clone(), ViewOptions::default());
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Read my note.");
    r.step(&mut cx, Purpose::Reply, None);
    read_call(&mut r, &mut cx, 1);
    let (_, first) = reply_step(&mut r, &mut cx, &mut view);
    r.reply(&mut cx, vec![Block::text("Milk.")], StopReason::End, None);
    r.end_step(&mut cx, StepOutcome::Complete);
    r.end_turn(&mut cx, TurnStop::Done, None);
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Thanks.");
    let through_seq = r.events.last().unwrap().seq;
    let trim = Trim {
        call: CallId::from("cal_0001"),
        head_bytes: 4,
        tail_bytes: 4,
        original_bytes: 24,
    };
    let c = Compacted {
        through_seq,
        trimmed: vec![trim],
        summary: None,
        tokens_before: 400,
        tokens_after: 380,
    };
    r.emit(&cx, Event::Compacted(c));
    let (step, second) = reply_step(&mut r, &mut cx, &mut view);
    assert!(first.hints.stable_prefix.is_none());
    let report = view.last_report().expect("a report").clone();
    assert_eq!(report.step, step);
    assert!(report.prefix_changed);
    assert_eq!(report.reasons, vec![PrefixReason::Compaction]);
    // The trimmed result is the fifth message.
    assert_eq!(report.carried, 4);
    assert!(view.compacted_here());
    assert_eq!(second.hints.cache_key.as_deref(), Some("ses_0001"));
    assert_eq!(first.messages.len(), 5);
    assert_eq!(second.hints.stable_prefix, Some(1 + 4 + 4));
}

#[test]
fn prefix_report_unchanged_after_tool_step() {
    let (mut view, _, second, step) = two_requests();
    let report = view.last_report().expect("a report").clone();
    assert_eq!(report.step, step);
    assert!(!report.prefix_changed);
    assert!(report.reasons.is_empty());
    assert_eq!(report.carried, 3);
    // Asked again for the same step: the same hints and report.
    let again = view.request(&step).unwrap();
    assert_eq!(again.hints.stable_prefix, second.hints.stable_prefix);
    assert_eq!(view.last_report(), Some(&report));
}
