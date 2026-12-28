// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `session_search` over scripted conversations: the four shapes, their
//! texts, the calling session never a hit, `this` reading text a
//! compaction removed, and an unknown id read the same as another app's.

use harness_core::contract::wait;
use harness_core::kits::memory::sessions_errors as codes;
use harness_core::search::{SessionLine, Speaker};
use harness_core::*;
use harness_testkit::fixtures;
use harness_toolkit::sessions::*;
use harness_tools::{ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

const DAY: Millis = 86_400_000;

fn cx(session: &str) -> ToolCtx {
    ToolCtx {
        session: SessionId::from(session),
        app: AppId::from("a1"),
        call: CallId::from("cal_1"),
        now: 0,
        child: None,
        result_cap: Some(65_536),
        turn: None,
        asker: None,
        approved: false,
    }
}

fn line(seq: Seq, at: Millis, speaker: Speaker, text: &str) -> SessionLine {
    SessionLine {
        seq,
        at,
        speaker,
        text: text.into(),
        untrusted: false,
    }
}

fn run(past: FakeSessions, session: &str, input: Value) -> ToolDone {
    let tool = sessions_kit(Arc::new(past)).remove(0);
    match wait(tool.call(&input, &cx(session))) {
        ToolOutput::Done(d) => d,
        other => panic!("{other:?}"),
    }
}

fn text(d: &ToolDone) -> String {
    d.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn args<const N: usize>(pairs: [(&str, &str); N]) -> Value {
    Value::object(pairs.map(|(k, v)| (k, Value::from(v))))
}

/// 2026-12-03 and 2026-11-20, in UTC.
const DEC_3: Millis = 20_790 * DAY;
const NOV_20: Millis = 20_777 * DAY;

// T-MEM-17-1
#[test]
fn discovery_result_has_count_entries_and_hint() {
    let past = FakeSessions::new()
        .with(
            "a1",
            "s_2",
            Some("Migration plan"),
            DEC_3,
            vec![line(
                2,
                DEC_3,
                Speaker::You,
                "run the migration on Friday night",
            )],
        )
        .with(
            "a1",
            "s_1",
            None,
            NOV_20,
            vec![line(
                4,
                NOV_20,
                Speaker::Assistant,
                "the migration needs a backup first",
            )],
        );
    let d = run(past, "s_3", args([("query", "migration")]));
    let want = [
        "2 conversations match (newest first):",
        "1. s_2 | 2026-12-03 | Migration plan",
        "   you: run the migration on Friday night",
        "2. s_1 | 2026-11-20 | Untitled",
        "   assistant: the migration needs a backup first",
        "To read one: session_search with session.",
    ];
    assert_eq!(text(&d), want.join("\n"));
    let meta = d.meta.expect("meta");
    assert_eq!(
        meta.get("sessions").and_then(|s| s.get("hits")),
        Some(&Value::from(2u64))
    );
    assert!(meta.get("untrusted").is_none());
}

// T-MEM-17-2
#[test]
fn current_session_is_never_a_hit() {
    let past = FakeSessions::new().with(
        "a1",
        "s_1",
        None,
        DEC_3,
        vec![line(2, DEC_3, Speaker::You, "the migration")],
    );
    let d = run(past, "s_1", args([("query", "migration")]));
    assert_eq!(d.error.map(|e| e.code), Some(codes::NONE.to_owned()));
    assert!(d.meta.is_none(), "no flag is set");
}

// T-MEM-18-1
#[test]
fn shape_is_chosen_by_arguments() {
    let shapes: Vec<Shape> = [
        args([("query", "migration")]),
        args([("query", "migration"), ("session", "s_1")]),
        args([("session", "s_1")]),
        args([("query", "  ")]),
    ]
    .iter()
    .map(shape)
    .collect();
    use Shape::*;
    assert_eq!(shapes, [Discovery, Within, HeadTail, Recent]);
}

// T-MEM-18-2
#[test]
fn head_tail_shows_three_and_three() {
    let lines = (1..=10)
        .map(|n| line(n, DEC_3 + n * 60_000, Speaker::You, &format!("message {n}")))
        .collect();
    let past = FakeSessions::new().with("a1", "s_1", None, DEC_3, lines);
    let d = run(past, "s_9", args([("session", "s_1")]));
    let t = text(&d);
    let shown: Vec<&str> = t.lines().collect();
    assert_eq!(shown[0], "s_1 | Untitled | 10 messages");
    assert!(shown[1].ends_with("you: message 1"), "{t}");
    assert!(shown[3].ends_with("you: message 3"), "{t}");
    assert_eq!(shown[4], "(... 4 messages between ...)");
    assert!(shown[5].ends_with("you: message 8"), "{t}");
    assert!(shown[7].ends_with("you: message 10"), "{t}");
    assert_eq!(shown.len(), 8);
}

// T-MEM-18-3
#[test]
fn this_finds_text_removed_by_compaction() {
    let events = fixtures::by_name("session-search-this")
        .expect("a fixture")
        .events;
    // The open turn is turn 8, which started at its `turn.start`.
    let open = events
        .iter()
        .rev()
        .find(|e| matches!(e.event, Event::TurnStart(_)))
        .expect("turn 8")
        .seq;
    let past = FakeSessions::new()
        .with(
            "a1",
            "s_this",
            None,
            DEC_3,
            harness_log::search::lines(&events, None),
        )
        .open_turn_at("s_this", open);
    let d = run(
        past,
        "s_this",
        args([("query", "kestrel"), ("session", "this")]),
    );
    let t = text(&d);
    assert!(t.starts_with("this conversation | 1 match\n"), "{t}");
    assert!(t.contains(fixtures::session_search::SAID), "{t}");
    // Reading `this` never adds `untrusted`.
    assert!(d.meta.expect("meta").get("untrusted").is_none());
    // The request of turn 8 before the call does not hold the word.
    let step = events
        .iter()
        .rev()
        .filter_map(|e| match &e.event {
            Event::StepStart(s) if s.purpose == Purpose::Reply => e.step.clone(),
            _ => None,
        })
        .nth(1)
        .expect("the step that called");
    let req = harness_log::request_for(&events, &step).unwrap();
    let json = String::from_utf8(req.bytes()).unwrap();
    assert!(!json.contains("kestrel"), "{json}");
}

// T-MEM-18-4
#[test]
fn wrong_id_and_foreign_id_read_the_same() {
    let past = || {
        FakeSessions::new().with(
            "a2",
            "s_other",
            None,
            DEC_3,
            vec![line(2, DEC_3, Speaker::You, "salary review")],
        )
    };
    let made_up = run(past(), "s_1", args([("session", "s_none")]));
    let foreign = run(past(), "s_1", args([("session", "s_other")]));
    assert_eq!(
        made_up.error.as_ref().map(|e| e.code.as_str()),
        Some(codes::UNKNOWN)
    );
    assert_eq!(text(&made_up), text(&foreign));
    assert_eq!(made_up.error, foreign.error);
}

#[test]
fn recent_lists_the_newest_and_a_slow_store_says_so() {
    let past = FakeSessions::new()
        .with("a1", "s_1", Some("Old"), NOV_20, Vec::new())
        .with("a1", "s_2", Some("Migration plan"), DEC_3, Vec::new());
    let d = run(past, "s_3", Value::object(Vec::<(&str, Value)>::new()));
    let want = "Recent conversations (newest first):\n1. s_2 | 2026-12-03 | Migration plan\n2. s_1 | 2026-11-20 | Old\nTo read one: session_search with session.";
    assert_eq!(text(&d), want);
    let d = run(FakeSessions::new().slow(), "s_3", args([("query", "x1")]));
    assert_eq!(d.error.map(|e| e.code), Some(codes::SLOW.to_owned()));
    let bad = run(FakeSessions::new(), "s_3", args([("query", "?!")]));
    assert_eq!(bad.error.map(|e| e.code), Some(codes::QUERY.to_owned()));
}

#[test]
fn a_hit_from_a_conversation_that_read_outside_content_is_marked() {
    let past = FakeSessions::new()
        .with(
            "a1",
            "s_2",
            None,
            DEC_3,
            vec![line(2, DEC_3, Speaker::You, "the budget")],
        )
        .untrusted("s_2");
    let d = run(past, "s_3", args([("query", "budget")]));
    assert_eq!(
        d.meta.expect("meta").get("untrusted"),
        Some(&Value::Bool(true))
    );
}

#[test]
fn the_start_and_end_of_a_conversation_that_read_outside_content_are_marked() {
    let lines = vec![
        line(1, DEC_3, Speaker::You, "read the page"),
        line(4, DEC_3, Speaker::Assistant, "the page says hello"),
    ];
    let marked = vec![
        lines[0].clone(),
        SessionLine {
            untrusted: true,
            ..lines[1].clone()
        },
    ];
    let clean = FakeSessions::new().with("a1", "s_2", None, DEC_3, lines);
    let d = run(clean, "s_3", args([("session", "s_2")]));
    assert!(d.meta.expect("meta").get("untrusted").is_none());
    let past = FakeSessions::new().with("a1", "s_2", None, DEC_3, marked);
    let d = run(past, "s_3", args([("session", "s_2")]));
    assert_eq!(
        d.meta.expect("meta").get("untrusted"),
        Some(&Value::Bool(true))
    );
}
