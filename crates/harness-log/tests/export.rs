// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session as a Markdown transcript: the person quoted, an open fence
//! closed, one line feed at the end, and a deleted memory never shown.

use harness_core::memory::Resolved;
use harness_core::*;
use harness_log::export::{markdown, ExportOptions};
use harness_testkit::fixtures;

fn ev(seq: Seq, turn: Option<&str>, step: Option<&str>, event: Event) -> SessionEvent {
    SessionEvent {
        session: SessionId::from("ses_1"),
        seq,
        at: 1_794_646_800_000 + seq,
        turn: turn.map(TurnId::from),
        step: step.map(StepId::from),
        event,
    }
}

fn kept(_: &MemoryRef) -> Resolved {
    Resolved::Text("Lives in Porto.".into())
}

// T-MEM-22-1
#[test]
fn markdown_export_quotes_person_and_closes_fences() {
    let start = fixtures::by_name("chat-basic").unwrap().events[0].clone();
    let reply = Assistant {
        content: vec![
            Block::Reasoning {
                text: "hidden".into(),
                elapsed_ms: None,
            },
            Block::text("Here:\n```\nLIS-OSL"),
        ],
        stop: StopReason::End,
        stream: Vec::new(),
        usage: None,
        continues: None,
    };
    let step = StepStart {
        purpose: Purpose::Reply,
        model: "local:small".into(),
        params: Params {
            max_output_tokens: 256,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        tools: None,
        memory_policy: None,
        vision: false,
    };
    let events = vec![
        start,
        ev(
            2,
            Some("t1"),
            None,
            Event::User(User {
                content: vec![Block::text("Find flights")],
            }),
        ),
        ev(3, Some("t1"), Some("s1"), Event::StepStart(step)),
        ev(4, Some("t1"), Some("s1"), Event::Assistant(reply)),
    ];
    let text = markdown(&events, Some("Trip plan"), &kept, &ExportOptions::default());
    assert!(text.starts_with("# Trip plan\n\nStarted "), "{text}");
    assert!(
        text.contains("\n\n> Find flights\n\nHere:\n```\nLIS-OSL\n```\n"),
        "{text}"
    );
    assert!(text.ends_with("```\n") && !text.ends_with("\n\n"), "{text}");
    assert!(!text.contains("hidden"));
    // An empty session is the heading and the date.
    let empty = markdown(&events[..1], None, &kept, &ExportOptions::default());
    assert!(
        empty.starts_with("# Untitled conversation\n\nStarted "),
        "{empty}"
    );
    assert_eq!(empty.lines().count(), 3);
}

// T-MEM-22-2
#[test]
fn export_shows_deleted_memory_marker() {
    let all = fixtures::by_name("memory-forget").unwrap().events;
    let last = all.last().unwrap().session.clone();
    let events: Vec<SessionEvent> = all.into_iter().filter(|e| e.session == last).collect();
    let gone = |r: &MemoryRef| match r.id.as_str() {
        "m_3" => Resolved::Deleted,
        _ => Resolved::Text("Plays chess on Sundays.".into()),
    };
    let options = ExportOptions {
        context: true,
        tools_full: true,
    };
    let text = markdown(&events, None, &gone, &options);
    assert!(text.contains("[memory deleted]"), "{text}");
    assert!(!text.contains("Has two cats"), "{text}");
    assert!(text.contains("> Context:"), "{text}");
    assert!(text.contains("- Used memory_search\n\n````"), "{text}");
}
