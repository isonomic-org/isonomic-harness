// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The plan from a view's numbers equals the plan from the log, trims
//! the oldest results first, keeps the open round whole, and never lets
//! a request pass the window.

use harness_compact::*;
use harness_core::*;
use harness_log::history::request_for;
use harness_log::tokens::{request_twelfths, Rate};
use harness_log::view::{HistoryView, ViewOptions};
use harness_testkit::gen::{log, Lcg, Shape};
use harness_testkit::tools::read_note;
use harness_testkit::{Ctx, Recorder};

const CASES: u64 = 200;

fn start(policy: Option<MemoryPolicy>) -> StepStart {
    StepStart {
        purpose: Purpose::Reply,
        memory_policy: policy,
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

fn config(budget: u64, context: Option<u64>) -> Config {
    Config {
        budget_tokens: budget,
        trim_over_bytes: 2_000,
        head_bytes: 400,
        tail_bytes: 200,
        summaries: true,
        keep_turns: 2,
        context_tokens: context,
        reply_tokens: 1_024,
        low_water: budget * 7 / 10,
        keep_user_tokens: 4_000,
        force: false,
        window_percent: 100,
        bias: 0,
    }
}

/// A generated open log, its probe and a seeded config. Odd seeds have
/// no memory and no continued reply, so a plan's numbers are sums by
/// turn; even seeds may have both.
fn case(seed: u64, turns: u32) -> (Vec<SessionEvent>, Probe, Config) {
    let plain = seed % 2 == 1;
    let shape = Shape {
        turns,
        memory: !plain,
        continues: !plain,
        ..Shape::default()
    };
    let events = log(seed, &shape);
    let mut g = Lcg(seed ^ 0x5eed);
    let turn = events.iter().rev().find_map(|e| e.turn.clone()).unwrap();
    let policy = g.chance(15).then_some(MemoryPolicy::Withheld);
    let probe = Probe {
        rate: Default::default(),
        session: events[0].session.clone(),
        turn,
        start: start(policy),
    };
    let budget = 500 + u64::from(g.below(3_501));
    let context = g
        .chance(70)
        .then(|| 2_000 + u64::from(g.below(6_001)) + 1_024);
    let mut cfg = config(budget, context);
    cfg.summaries = g.chance(60);
    cfg.keep_turns = g.below(5);
    cfg.force = g.chance(15);
    cfg.bias = u64::from(g.below(3)) * u64::from(g.below(200));
    cfg.window_percent = [100, 85, 70][g.below(3) as usize];
    cfg.trim_over_bytes = 1_000 + u64::from(g.below(3_000));
    (events, probe, cfg)
}

fn view(events: &[SessionEvent]) -> HistoryView {
    HistoryView::from_log(events, ViewOptions::default()).unwrap()
}

#[test]
fn plan_view_equals_plan() {
    for seed in 1..=CASES {
        let (events, probe, cfg) = case(seed, 40);
        let want = plan(&events, &probe, &cfg);
        let got = plan_view(&view(&events), &probe, &cfg);
        assert_eq!(got, want, "seed {seed}, {cfg:?}");
    }
}

/// The estimate of the probed request once `extra` is written.
fn after(events: &[SessionEvent], probe: &Probe, extra: &[Compacted], bias: u64) -> u64 {
    let mut events = events.to_vec();
    for c in extra {
        let last = events.last().unwrap().clone();
        events.push(SessionEvent {
            seq: last.seq + 1,
            turn: Some(probe.turn.clone()),
            step: None,
            event: Event::Compacted(c.clone()),
            ..last
        });
    }
    estimate(&events, probe, None) + bias
}

#[test]
fn plan_never_exceeds_window() {
    for seed in 1..=CASES {
        let (events, probe, mut cfg) = case(seed, 40);
        let mut g = Lcg(seed);
        cfg.context_tokens = Some(1_000 + u64::from(g.below(7_001)) + cfg.reply_tokens);
        let window = cfg.window().unwrap();
        let mut written = Vec::new();
        let mut p = plan_view(&view(&events), &probe, &cfg);
        if let Plan::Summarize { trim, turns, .. } = p {
            // The summary step writes its summary; the reply step plans
            // again with summaries off, as the loop does.
            written.extend(trim);
            written.push(Compacted {
                through_seq: 0,
                trimmed: vec![],
                summary: Some(Summary {
                    text: "x".repeat(2_048),
                    turns,
                    carry: vec![],
                }),
                tokens_before: 0,
                tokens_after: 0,
            });
            let mut now = events.clone();
            for c in &written {
                let last = now.last().unwrap().clone();
                now.push(SessionEvent {
                    seq: last.seq + 1,
                    turn: Some(probe.turn.clone()),
                    step: None,
                    event: Event::Compacted(c.clone()),
                    ..last
                });
            }
            cfg.summaries = false;
            p = plan_view(&view(&now), &probe, &cfg);
            assert!(!matches!(p, Plan::Summarize { .. }), "seed {seed}");
        }
        match p {
            Plan::TooLarge { window: w, tokens } => {
                assert_eq!(w, window, "seed {seed}");
                assert!(tokens > window, "seed {seed}");
            }
            Plan::Fits { tokens } => {
                assert!(tokens <= window, "seed {seed}: {tokens} over {window}");
            }
            Plan::Compact(c) => {
                written.push(c);
                let tokens = after(&events, &probe, &written, cfg.bias);
                assert!(tokens <= window, "seed {seed}: {tokens} over {window}");
            }
            Plan::Summarize { .. } => unreachable!(),
        }
    }
}

fn session_start() -> SessionStart {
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

fn call(r: &mut Recorder, cx: &mut Ctx, id: &str, bytes: usize) {
    r.call(
        cx,
        ToolCall {
            call: CallId::from(id),
            tool: "read_note".into(),
            kind: ToolKind::Engine,
            input: Value::object([("id", Value::from(id))]),
            input_raw: None,
            effects: vec![],
            batch: None,
            child: None,
        },
    );
    let line = "a line of the note\n".repeat(bytes / 19 + 1);
    let result = ToolResult {
        meta: None,
        call: CallId::from(id),
        outcome: ToolOutcome::Ok,
        content: vec![Block::text(&line[..bytes])],
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
    };
    r.result(cx, result, 10);
}

/// Closed turns with one result each of these sizes, then an open turn.
fn closed(sizes: &[usize]) -> (Recorder, Ctx) {
    let mut r = Recorder::new();
    let mut cx = r.session(session_start(), "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant.");
    for (i, n) in sizes.iter().enumerate() {
        r.turn(&mut cx, Cause::User, None);
        r.user(&mut cx, &format!("Read note {i}."));
        r.step(&mut cx, Purpose::Reply, (i == 0).then(|| vec![read_note()]));
        r.reply(&mut cx, vec![], StopReason::ToolUse, None);
        call(&mut r, &mut cx, &format!("c{}", i + 1), *n);
        r.end_step(&mut cx, StepOutcome::ToolCalls);
        r.step(&mut cx, Purpose::Reply, None);
        r.reply(&mut cx, vec![Block::text("Read.")], StopReason::End, None);
        r.end_step(&mut cx, StepOutcome::Complete);
        r.end_turn(&mut cx, TurnStop::Done, None);
    }
    r.turn(&mut cx, Cause::User, None);
    (r, cx)
}

fn probe_of(cx: &Ctx) -> Probe {
    Probe {
        rate: Default::default(),
        session: cx.session.clone(),
        turn: cx.turn.clone().unwrap(),
        start: start(None),
    }
}

/// Twelfths of the probed request.
fn twelfths(events: &[SessionEvent], probe: &Probe) -> u64 {
    let mut events = events.to_vec();
    let last = events.last().unwrap().clone();
    events.push(SessionEvent {
        seq: last.seq + 1,
        turn: Some(probe.turn.clone()),
        step: Some(StepId::from("probe")),
        event: Event::StepStart(probe.start.clone()),
        ..last
    });
    let req = request_for(&events, &StepId::from("probe")).unwrap();
    request_twelfths(&req, Rate::default())
}

#[test]
fn too_large_names_both_numbers() {
    // A system text of about 4,000 tokens and a message of about 5,000,
    // padded to 9,000 tokens: 98,171 to 98,181 twelfths.
    let build = |pad: usize| {
        let mut r = Recorder::new();
        let mut cx = r.session(session_start(), "local:small");
        r.preset_prompt(&mut cx, &"system ".repeat(2_078));
        r.turn(&mut cx, Cause::User, None);
        r.user(&mut cx, &"x".repeat(14_000 + pad));
        let probe = probe_of(&cx);
        (r.events, probe)
    };
    let (events, probe) = build(0);
    let base = twelfths(&events, &probe);
    assert!(base < 98_171, "{base}");
    let (events, probe) = build((98_171 - base).div_ceil(3) as usize);
    let mut cfg = config(24_000, Some(9_000));
    cfg.reply_tokens = 1_000;
    let want = Plan::TooLarge {
        tokens: 9_000,
        window: 8_000,
    };
    assert_eq!(plan_view(&view(&events), &probe, &cfg), want);
    assert_eq!(plan(&events, &probe, &cfg), want);
}

#[test]
fn trim_candidates_oldest_first_over_threshold() {
    let (r, cx) = closed(&[9_000, 3_000, 12_000]);
    let probe = probe_of(&cx);
    let mut cfg = config(24_000, None);
    (cfg.trim_over_bytes, cfg.head_bytes, cfg.tail_bytes) = (8_192, 2_048, 1_024);
    cfg.summaries = false;
    let before = estimate(&r.events, &probe, None);
    let one = Compacted {
        through_seq: 0,
        trimmed: vec![Trim {
            call: CallId::from("c1"),
            original_bytes: 9_000,
            head_bytes: 2_048,
            tail_bytes: 1_024,
        }],
        summary: None,
        tokens_before: 0,
        tokens_after: 0,
    };
    // Over the budget, and one trim is not enough for the low-water mark.
    cfg.budget_tokens = before - 1;
    cfg.low_water = estimate(&r.events, &probe, Some(&one)) - 1;
    let Plan::Compact(c) = plan_view(&view(&r.events), &probe, &cfg) else {
        panic!("expected trims")
    };
    let calls: Vec<&str> = c.trimmed.iter().map(|t| t.call.as_str()).collect();
    assert_eq!(calls, ["c1", "c3"]);
    assert!(c
        .trimmed
        .iter()
        .all(|t| (t.head_bytes, t.tail_bytes) == (2_048, 1_024)));
    assert_eq!(plan(&r.events, &probe, &cfg), Plan::Compact(c));
}

#[test]
fn open_tool_round_is_not_trimmed() {
    let (mut r, mut cx) = closed(&[]);
    r.user(&mut cx, "Read the long note.");
    r.step(&mut cx, Purpose::Reply, Some(vec![read_note()]));
    r.reply(&mut cx, vec![], StopReason::ToolUse, None);
    call(&mut r, &mut cx, "c9", 20_000);
    r.end_step(&mut cx, StepOutcome::ToolCalls);
    let probe = probe_of(&cx);
    let mut cfg = config(1_000, None);
    cfg.summaries = false;
    assert!(estimate(&r.events, &probe, None) > 1_000);
    let p = plan_view(&view(&r.events), &probe, &cfg);
    assert!(matches!(p, Plan::Fits { .. }), "{p:?}");
    assert_eq!(plan(&r.events, &probe, &cfg), p);
}

#[test]
fn generated_plans_take_every_path() {
    let mut kinds = std::collections::BTreeMap::new();
    for seed in 1..=CASES {
        let (events, probe, cfg) = case(seed, 40);
        let kind = match plan_view(&view(&events), &probe, &cfg) {
            Plan::Fits { .. } => "fits",
            Plan::Compact(c) if c.summary.is_some() => "note",
            Plan::Compact(_) => "trims",
            Plan::Summarize { .. } => "summary",
            Plan::TooLarge { .. } => "too large",
        };
        *kinds.entry(kind).or_insert(0) += 1;
    }
    // Too large needs an open turn over the window: a test of its own.
    for kind in ["fits", "trims", "note", "summary"] {
        assert!(kinds.get(kind).is_some_and(|n| *n >= 5), "{kinds:?}");
    }
}
