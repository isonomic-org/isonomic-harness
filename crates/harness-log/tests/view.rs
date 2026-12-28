// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The view: built event by event or from the log, the same history.

use harness_core::*;
use harness_log::history::request_for;
use harness_log::view::{HistoryView, ViewOptions};
use harness_testkit::gen::{log, Shape};
use harness_testkit::tools::read_note;
use harness_testkit::Recorder;

fn steps(events: &[SessionEvent]) -> Vec<StepId> {
    let ids = events.iter().filter_map(|e| match &e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    ids.collect()
}

#[test]
fn view_apply_matches_from_log() {
    let shape = Shape {
        turns: 4,
        ..Shape::default()
    };
    let mut seed = 1;
    let events = loop {
        let events = log(seed, &shape);
        if events.len() >= 30 {
            break events[..30].to_vec();
        }
        seed += 1;
    };
    let mut applied = HistoryView::new(events[0].session.clone(), ViewOptions::default());
    for e in &events {
        applied.apply(e);
    }
    let mut built = HistoryView::from_log(&events, ViewOptions::default()).unwrap();
    assert_eq!(applied.system(), built.system());
    assert_eq!(applied.tools(), built.tools());
    assert!(!applied.system().is_empty());
    for step in steps(&events) {
        let a = applied.request(&step).unwrap();
        let b = built.request(&step).unwrap();
        assert_eq!(a.bytes(), b.bytes(), "step {step}");
    }
}

/// A session whose reply step reported `input` tokens (output 120, of
/// them 20 reasoning) and called a tool whose result, 708 plain
/// characters, is worth 200 tokens with its message: the view after it,
/// the open turn and the next reply step's start.
fn anchored(input: u64) -> (Recorder, HistoryView, TurnId, StepStart) {
    let mut r = Recorder::new();
    let mut cx = r.session(interactive_start(), "local:small");
    r.preset_prompt(&mut cx, &"word ".repeat(727));
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Read the note.");
    r.step(&mut cx, Purpose::Reply, Some(vec![read_note()]));
    r.reply(
        &mut cx,
        vec![Block::text("Reading.")],
        StopReason::ToolUse,
        None,
    );
    if let Some(Event::Assistant(a)) = r.events.last_mut().map(|e| &mut e.event) {
        a.usage = Some(Usage {
            input_tokens: input,
            output_tokens: 120,
            reasoning_tokens: 20,
            ..Usage::default()
        });
    }
    let call = ToolCall {
        call: CallId::from("cal_0001"),
        tool: "read_note".into(),
        kind: ToolKind::Engine,
        input: Value::object([("id", Value::from("n1"))]),
        input_raw: None,
        effects: vec![],
        batch: None,
        child: None,
    };
    r.call(&mut cx, call);
    let mut result = ToolResult {
        meta: None,
        call: CallId::from("cal_0001"),
        outcome: ToolOutcome::Ok,
        content: vec![Block::text("a".repeat(708))],
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
    };
    result.duration_ms = Some(5);
    r.result(&mut cx, result, 5);
    r.end_step(&mut cx, StepOutcome::ToolCalls);
    let view = HistoryView::from_log(&r.events, ViewOptions::default()).unwrap();
    let start = StepStart {
        purpose: Purpose::Reply,
        memory_policy: None,
        model: "local:small".into(),
        params: Params {
            max_output_tokens: 2048,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        tools: None,
        vision: false,
    };
    (r, view, cx.turn.unwrap(), start)
}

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

/// The table estimate of the anchor's own request.
fn anchor_table(r: &Recorder) -> u64 {
    let step = r.events.iter().find_map(|e| match &e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    request_for(&r.events, &step.unwrap())
        .unwrap()
        .estimate_tokens()
}

#[test]
fn anchored_estimate_adds_delta() {
    let (r, view, turn, start) = anchored(1_300);
    let table = anchor_table(&r);
    assert!((900..=1_300).contains(&table), "its own request: {table}");
    // 1,300 reported, 120 - 20 visible output, 200 added.
    assert_eq!(view.estimate(&turn, &start), 1_600);
    let anchor = view.anchor().expect("an anchor");
    assert_eq!(anchor.input_tokens, 1_300);
    assert_eq!(anchor.visible_output, 100);
    assert_eq!(anchor.added, 48 + 3 * 708);
    let table = view.table_estimate(&turn, &start);
    assert_eq!(view.bias(&turn, &start), 1_600 - table);
}

#[test]
fn anchor_below_table_is_ignored() {
    let (r, view, turn, start) = anchored(900);
    assert!(anchor_table(&r) > 900);
    assert_eq!(
        view.estimate(&turn, &start),
        view.table_estimate(&turn, &start)
    );
    assert!(view.anchor().is_none());
    assert_eq!(view.bias(&turn, &start), 0);
}

#[test]
fn compaction_drops_anchor() {
    let (r, mut view, turn, start) = anchored(1_300);
    assert!(view.anchor().is_some());
    let last = r.events.last().unwrap();
    let c = Compacted {
        through_seq: last.seq,
        trimmed: vec![],
        summary: None,
        tokens_before: 1_600,
        tokens_after: 1_600,
    };
    view.apply(&SessionEvent {
        session: last.session.clone(),
        seq: last.seq + 1,
        at: last.at,
        turn: Some(turn.clone()),
        step: None,
        event: Event::Compacted(c),
    });
    assert!(!view.damaged());
    assert!(view.anchor().is_none());
    assert_eq!(
        view.estimate(&turn, &start),
        view.table_estimate(&turn, &start)
    );
}

#[test]
fn trimmed_result_renders_head_marker_tail() {
    let mut r = Recorder::new();
    let mut cx = r.session(interactive_start(), "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant.");
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Read the note.");
    r.step(&mut cx, Purpose::Reply, Some(vec![read_note()]));
    r.reply(&mut cx, vec![], StopReason::ToolUse, None);
    let text: String = (0..9_000)
        .map(|i| (b'a' + (i % 26) as u8) as char)
        .collect();
    let call = ToolCall {
        call: CallId::from("cal_0001"),
        tool: "read_note".into(),
        kind: ToolKind::Engine,
        input: Value::object([("id", Value::from("n1"))]),
        input_raw: None,
        effects: vec![],
        batch: None,
        child: None,
    };
    r.call(&mut cx, call);
    let result = ToolResult {
        meta: None,
        call: CallId::from("cal_0001"),
        outcome: ToolOutcome::Ok,
        content: vec![Block::text(&text)],
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
    };
    r.result(&mut cx, result, 5);
    r.end_step(&mut cx, StepOutcome::ToolCalls);
    let trim = Trim {
        call: CallId::from("cal_0001"),
        original_bytes: 9_000,
        head_bytes: 2_048,
        tail_bytes: 1_024,
    };
    let c = Compacted {
        through_seq: r.events.last().unwrap().seq,
        trimmed: vec![trim],
        summary: None,
        tokens_before: 3_000,
        tokens_after: 1_000,
    };
    r.emit(&cx, Event::Compacted(c));
    r.step(&mut cx, Purpose::Reply, None);
    let step = cx.step.clone().unwrap();
    let mut view = HistoryView::from_log(&r.events, ViewOptions::default()).unwrap();
    let req = view.request(&step).unwrap();
    assert_eq!(req.bytes(), request_for(&r.events, &step).unwrap().bytes());
    let shown = req
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .find_map(|p| match p {
            harness_log::Part::ToolResult { content, .. } => Some(content.clone()),
            _ => None,
        });
    let want = format!(
        "{}\n[… 5928 bytes trimmed …]\n{}",
        &text[..2_048],
        &text[9_000 - 1_024..]
    );
    assert_eq!(shown, Some(vec![harness_log::Part::Text { text: want }]));
}
