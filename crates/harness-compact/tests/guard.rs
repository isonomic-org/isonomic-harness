// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The summary guard: which summary replies are kept, and two strikes
//! turning summary steps off.

use harness_compact::guard::{
    judge_summary, strikes, summaries_off, Discard, SummaryReply, Verdict,
};
use harness_compact::*;
use harness_core::*;
use harness_log::view::{HistoryView, ViewOptions};
use harness_testkit::gen::{log, Shape};
use harness_testkit::{Ctx, Recorder};

fn start() -> StepStart {
    StepStart {
        purpose: Purpose::Reply,
        memory_policy: None,
        model: "local:small".into(),
        params: Params {
            max_output_tokens: 1_024,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        tools: None,
        vision: false,
    }
}

fn config() -> Config {
    Config {
        budget_tokens: 2_000,
        trim_over_bytes: 1_024,
        head_bytes: 256,
        tail_bytes: 128,
        summaries: true,
        keep_turns: 1,
        context_tokens: None,
        reply_tokens: 1_024,
        low_water: 1_400,
        keep_user_tokens: 0,
        force: false,
        window_percent: 100,
        bias: 0,
    }
}

/// Plain text that estimates `tokens` tokens: 40/11 characters a token.
fn of_tokens(tokens: usize) -> String {
    "abcd ".repeat(tokens * 8 / 11)
}

fn session() -> (Recorder, Ctx) {
    let mut r = Recorder::new();
    let s = SessionStart {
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
    };
    let mut cx = r.session(s, "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant.");
    (r, cx)
}

/// A closed turn whose person's message estimates about `tokens` tokens.
fn turn(r: &mut Recorder, cx: &mut Ctx, tokens: usize) -> TurnId {
    r.turn(cx, Cause::User, None);
    r.user(cx, &of_tokens(tokens));
    r.step(cx, Purpose::Reply, None);
    r.reply(cx, vec![Block::text("Noted.")], StopReason::End, None);
    r.end_step(cx, StepOutcome::Complete);
    r.end_turn(cx, TurnStop::Done, None);
    cx.turn.clone().unwrap()
}

/// A summary step whose reply is not kept: no `compacted` event follows.
fn discarded(r: &mut Recorder, cx: &mut Ctx) {
    r.step(cx, Purpose::Summary, None);
    r.reply(
        cx,
        vec![Block::text("Goal: x")],
        StopReason::MaxTokens,
        None,
    );
    r.end_step(cx, StepOutcome::Complete);
}

fn probe(cx: &Ctx) -> Probe {
    Probe {
        rate: Default::default(),
        session: cx.session.clone(),
        turn: cx.turn.clone().unwrap(),
        start: start(),
    }
}

fn reply(text: &str, cut: bool, called: bool, with: u64) -> SummaryReply<'_> {
    SummaryReply {
        text,
        cut,
        called,
        tokens_without: 1_000,
        tokens_with: with,
    }
}

#[test]
fn judge_order_is_cut_call_empty_not_smaller() {
    let d = |x| Verdict::Discard(x);
    assert_eq!(
        judge_summary(&reply(" ", true, true, 2_000)),
        d(Discard::Cut)
    );
    assert_eq!(
        judge_summary(&reply(" ", false, true, 2_000)),
        d(Discard::Call)
    );
    assert_eq!(
        judge_summary(&reply(" \n", false, false, 2_000)),
        d(Discard::Empty)
    );
    assert_eq!(
        judge_summary(&reply("Goal: x", false, false, 1_000)),
        d(Discard::NotSmaller)
    );
    assert_eq!(
        judge_summary(&reply("Goal: x", false, false, 999)),
        Verdict::Keep
    );
}

#[test]
fn summary_that_does_not_shrink_is_discarded() {
    // Two turns of about 950 tokens each are summarised by a text of
    // about 2,100 tokens.
    let (mut r, mut cx) = session();
    let turns = vec![turn(&mut r, &mut cx, 950), turn(&mut r, &mut cx, 950)];
    turn(&mut r, &mut cx, 10);
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "And now?");
    let p = probe(&cx);
    let without = estimate(&r.events, &p, None);
    let text = of_tokens(2_100);
    r.step(&mut cx, Purpose::Summary, None);
    r.reply(&mut cx, vec![Block::text(&text)], StopReason::End, None);
    r.end_step(&mut cx, StepOutcome::Complete);
    let c = summarized_carrying(&r.events, &p, turns, vec![], text.clone(), without);
    let verdict = judge_summary(&SummaryReply {
        text: &text,
        cut: false,
        called: false,
        tokens_without: without,
        tokens_with: c.tokens_after,
    });
    assert!(without > 1_900, "{without}");
    assert!(c.tokens_after > without, "{} {without}", c.tokens_after);
    assert_eq!(verdict, Verdict::Discard(Discard::NotSmaller));
}

#[test]
fn two_strikes_turn_summaries_off() {
    // Five turns over the budget; summary steps in turns 3 and 4 left no
    // summary behind.
    let build = |strike: bool| {
        let (mut r, mut cx) = session();
        for i in 0..4 {
            r.turn(&mut cx, Cause::User, None);
            r.user(&mut cx, &of_tokens(600));
            if strike && i >= 2 {
                discarded(&mut r, &mut cx);
            }
            r.step(&mut cx, Purpose::Reply, None);
            r.reply(&mut cx, vec![Block::text("Noted.")], StopReason::End, None);
            r.end_step(&mut cx, StepOutcome::Complete);
            r.end_turn(&mut cx, TurnStop::Done, None);
        }
        r.turn(&mut cx, Cause::User, None);
        r.user(&mut cx, "And now?");
        (r, cx)
    };
    let (r, cx) = build(false);
    assert_eq!(strikes(&r.events), 0);
    let plan_of = |events: &[SessionEvent]| {
        let view = HistoryView::from_log(events, ViewOptions::default()).unwrap();
        let p = probe(&cx);
        let planned = plan(events, &p, &config());
        assert_eq!(plan_view(&view, &p, &config()), planned);
        planned
    };
    assert!(matches!(plan_of(&r.events), Plan::Summarize { .. }));
    let (r, _) = build(true);
    assert_eq!(strikes(&r.events), 2);
    assert!(summaries_off(strikes(&r.events)));
    let planned = plan_of(&r.events);
    assert!(!matches!(planned, Plan::Summarize { .. }), "{planned:?}");
    // A person's request still may summarise.
    let forced = Config {
        force: true,
        ..config()
    };
    let p = Probe {
        rate: Default::default(),
        turn: r.events.last().unwrap().turn.clone().unwrap(),
        ..probe(&cx)
    };
    assert!(matches!(
        plan(&r.events, &p, &forced),
        Plan::Summarize { .. }
    ));
}

/// Each session's own events.
fn by_session(events: &[SessionEvent]) -> Vec<Vec<SessionEvent>> {
    let mut ids: Vec<&SessionId> = events.iter().map(|e| &e.session).collect();
    ids.sort();
    ids.dedup();
    let own = |id: &SessionId| {
        events
            .iter()
            .filter(|e| &e.session == id)
            .cloned()
            .collect()
    };
    ids.into_iter().map(own).collect()
}

fn check(events: &[SessionEvent], at: &str) -> u32 {
    let mut view = HistoryView::new(events[0].session.clone(), ViewOptions::default());
    let mut most = 0;
    for (i, e) in events.iter().enumerate() {
        view.apply(e);
        let want = strikes(&events[..=i]);
        assert_eq!(view.summary_strikes(), want, "{at}, event {i}");
        most = most.max(want);
    }
    most
}

#[test]
fn strikes_match_view() {
    let mut most = 0;
    for f in harness_testkit::fixtures::all() {
        for events in by_session(&f.events) {
            most = most.max(check(&events, f.name));
        }
    }
    for seed in 1..=100 {
        most = most.max(check(
            &log(seed, &Shape::default()),
            &format!("seed {seed}"),
        ));
    }
    // A summary kept after two that were not: the count starts again.
    let (mut r, mut cx) = session();
    let t = turn(&mut r, &mut cx, 50);
    discarded(&mut r, &mut cx);
    discarded(&mut r, &mut cx);
    r.step(&mut cx, Purpose::Summary, None);
    r.reply(&mut cx, vec![Block::text("Goal: x")], StopReason::End, None);
    r.end_step(&mut cx, StepOutcome::Complete);
    let c = Compacted {
        through_seq: r.events.last().unwrap().seq,
        trimmed: vec![],
        summary: Some(Summary {
            text: "Goal: x".into(),
            turns: vec![t],
            carry: vec![],
        }),
        tokens_before: 1_000,
        tokens_after: 500,
    };
    r.emit(&cx, Event::Compacted(c));
    // The third step counts from its end until its summary is recorded.
    assert_eq!(check(&r.events, "kept"), 3);
    assert_eq!(strikes(&r.events), 0);
    assert!(most >= 2, "{most}");
}
