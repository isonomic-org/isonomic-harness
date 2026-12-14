// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A compaction that starts over the budget goes on to the low-water
//! mark.

use harness_compact::*;
use harness_core::*;
use harness_log::history::request_for;
use harness_log::tokens::{request_twelfths, Rate};
use harness_testkit::tools::read_note;
use harness_testkit::{Ctx, Recorder};

/// Plain text whose trim to 100 and 100 bytes saves 4,365 twelfths: 1,485
/// bytes leave, the marker of four digits costs 90 twelfths.
fn trimmable() -> String {
    "abcdefghij ".repeat(160)[..1_685].to_owned()
}

fn start(tools: Option<Vec<ToolSpec>>) -> StepStart {
    StepStart {
        purpose: Purpose::Reply,
        memory_policy: None,
        model: "local:small".into(),
        params: Params {
            max_output_tokens: 1_024,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        tools,
    }
}

/// Six closed turns with one trimmable result each, then an open turn
/// whose message is `pad` plain characters long.
fn session(pad: usize) -> (Recorder, Ctx) {
    let mut r = Recorder::new();
    let s = SessionStart {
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
    for i in 0..6 {
        r.turn(&mut cx, Cause::User, None);
        r.user(&mut cx, &format!("Read note {i}."));
        let tools = (i == 0).then(|| vec![read_note()]);
        r.step(&mut cx, Purpose::Reply, tools);
        r.reply(&mut cx, vec![], StopReason::ToolUse, None);
        let id = format!("cal_{i:04}");
        let input = Value::object([("id", Value::from(format!("n{i}")))]);
        r.call(
            &mut cx,
            ToolCall {
                call: CallId::from(id.as_str()),
                tool: "read_note".into(),
                kind: ToolKind::Engine,
                input,
                input_raw: None,
                effects: vec![],
                batch: None,
                child: None,
            },
        );
        let result = ToolResult {
            meta: None,
            call: CallId::from(id.as_str()),
            outcome: ToolOutcome::Ok,
            content: vec![Block::text(trimmable())],
            error: None,
            truncated: None,
            duration_ms: None,
            display: None,
        };
        r.result(&mut cx, result, 10);
        r.end_step(&mut cx, StepOutcome::ToolCalls);
        r.step(&mut cx, Purpose::Reply, None);
        r.reply(&mut cx, vec![Block::text("Read.")], StopReason::End, None);
        r.end_step(&mut cx, StepOutcome::Complete);
        r.end_turn(&mut cx, TurnStop::Done, None);
    }
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, &"x".repeat(pad));
    (r, cx)
}

/// Twelfths of the probed request.
fn twelfths(r: &Recorder, cx: &Ctx) -> u64 {
    let mut events = r.events.clone();
    let last = events.last().unwrap().clone();
    events.push(SessionEvent {
        seq: last.seq + 1,
        step: Some(StepId::from("probe")),
        event: Event::StepStart(start(None)),
        turn: cx.turn.clone(),
        ..last
    });
    let req = request_for(&events, &StepId::from("probe")).unwrap();
    request_twelfths(&req, Rate::default())
}

fn config() -> Config {
    Config {
        budget_tokens: 6_092,
        trim_over_bytes: 1_000,
        head_bytes: 100,
        tail_bytes: 100,
        summaries: false,
        keep_turns: 4,
        context_tokens: Some(8_192),
        reply_tokens: 1_024,
        low_water: 4_264,
        keep_user_tokens: 2_000,
        force: false,
        window_percent: 100,
        bias: 0,
    }
}

/// The session padded so that its request estimates 6,100 tokens.
fn at_6100() -> (Recorder, Ctx, Probe) {
    let (r, cx) = session(0);
    let base = twelfths(&r, &cx);
    // 6,100 tokens with the margin, and 4,100 once five results lose
    // 4,365 twelfths each: 66,542 to 66,545 twelfths.
    let pad = (66_542 - base).div_ceil(3) as usize;
    let (r, cx) = session(pad);
    let probe = Probe {
        session: cx.session.clone(),
        turn: cx.turn.clone().unwrap(),
        start: start(None),
    };
    (r, cx, probe)
}

// T-RUN-06-2
#[test]
fn plan_compacts_to_low_water() {
    let (r, _cx, probe) = at_6100();
    assert_eq!(estimate(&r.events, &probe, None), 6_100);
    let Plan::Compact(c) = plan(&r.events, &probe, &config()) else {
        panic!("expected trims")
    };
    assert_eq!(c.trimmed.len(), 5);
    assert_eq!(c.tokens_before, 6_100);
    assert_eq!(c.tokens_after, 4_100);
    let calls: Vec<&str> = c.trimmed.iter().map(|t| t.call.as_str()).collect();
    assert_eq!(
        calls,
        ["cal_0000", "cal_0001", "cal_0002", "cal_0003", "cal_0004"]
    );
    // A budget that is met stops nothing early: under the trigger, it fits.
    let roomy = Config {
        budget_tokens: 6_100,
        ..config()
    };
    assert_eq!(
        plan(&r.events, &probe, &roomy),
        Plan::Fits { tokens: 6_100 }
    );
}
