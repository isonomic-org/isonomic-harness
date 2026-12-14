// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The context snapshot: a request as readable lines, on a hand-made
//! request and on the first reply after a compaction in a fixture.
//! `UPDATE_SNAPSHOTS=1 cargo test -p harness-log --test render` rewrites
//! the committed snapshot.

use harness_core::*;
use harness_log::render::{context_snapshot, SNAPSHOT_LINE};
use harness_log::*;
use harness_testkit::fixtures;
use std::collections::BTreeMap;

const AFTER_COMPACTION: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/context-after-compaction.txt"
);

fn request(system: String, messages: Vec<Message>) -> ModelRequest {
    ModelRequest {
        model: "test".into(),
        params: Params {
            max_output_tokens: 256,
            reasoning: Reasoning::Off,
            options: BTreeMap::new(),
        },
        system,
        messages,
        tools: Vec::new(),
        prefill: false,
        privacy: Vec::new(),
        redacted: Vec::new(),
        as_of: 0,
        hints: Default::default(),
    }
}

fn text(role: Role, text: &str) -> Message {
    Message {
        role,
        content: vec![Part::Text { text: text.into() }],
    }
}

fn is_hex(s: &str) -> bool {
    s.len() == 16 && s.chars().all(|c| c.is_ascii_hexdigit())
}

// T-EVL-08-2
#[test]
fn context_snapshot_cuts_lines_at_160() {
    let long = "a".repeat(400);
    let req = request("s".repeat(2000), vec![text(Role::User, &long)]);
    let snap = context_snapshot(&req);
    assert!(snap.ends_with('\n'));
    let lines: Vec<&str> = snap.lines().collect();
    let digest = lines[0].strip_prefix("<SYSTEM 2000 bytes ").unwrap();
    assert!(is_hex(digest.strip_suffix('>').unwrap()), "{}", lines[0]);
    assert_eq!(lines[1], format!("<TOOLS 0 {}>", future::fnv1a64(b"")));
    let cut = format!("user: {} [+240]", "a".repeat(SNAPSHOT_LINE));
    assert_eq!(lines[2], cut);
    assert_eq!(lines.len(), 3);
    assert_eq!(context_snapshot(&req), snap, "the same text every time");
}

#[test]
fn context_snapshot_shows_calls_results_and_other_parts() {
    let call = CallId::from("c_1");
    let input = Value::object([("zone", Value::from("UTC"))]);
    let mut req = request(
        "You help.".into(),
        vec![
            text(Role::User, "two\nlines"),
            Message {
                role: Role::Assistant,
                content: vec![Part::ToolCall {
                    call: call.clone(),
                    tool: "now".into(),
                    input,
                }],
            },
            Message {
                role: Role::Tool,
                content: vec![Part::ToolResult {
                    call,
                    outcome: ToolOutcome::Error,
                    content: vec![Part::Text {
                        text: "no clock".into(),
                    }],
                }],
            },
            Message {
                role: Role::User,
                content: vec![
                    Part::Summary {
                        text: "Earlier".into(),
                    },
                    Part::Mention {
                        target: "note".into(),
                        id: "n_1".into(),
                        label: "Plan".into(),
                    },
                ],
            },
        ],
    );
    req.tools.push(harness_testkit::tools::now());
    let snap = context_snapshot(&req);
    let lines: Vec<&str> = snap.lines().collect();
    assert_eq!(
        lines[0],
        format!("<SYSTEM 9 bytes {}>", future::fnv1a64(b"You help."))
    );
    assert!(lines[1].starts_with("<TOOLS 1 "), "{}", lines[1]);
    assert_eq!(
        &lines[2..],
        [
            "user: two\\nlines",
            "call now {\"zone\":\"UTC\"}",
            "result error no clock",
            "user: Earlier",
            "user: [mention]",
        ]
    );
}

// T-EVL-08-4
#[test]
fn context_snapshot_after_compaction_matches() {
    let f = fixtures::by_name("autonomous-run").unwrap();
    let purpose = |e: &SessionEvent| match &e.event {
        Event::StepStart(s) => Some((s.purpose.clone(), e.step.clone().unwrap())),
        _ => None,
    };
    let starts: Vec<(Purpose, StepId)> = f.events.iter().filter_map(purpose).collect();
    let summary = starts
        .iter()
        .position(|(p, _)| *p == Purpose::Summary)
        .unwrap();
    let (_, step) = starts[summary + 1..]
        .iter()
        .find(|(p, _)| *p == Purpose::Reply)
        .unwrap();
    let req = request_for(&f.events, step).unwrap();
    let now = context_snapshot(&req);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(AFTER_COMPACTION, &now).unwrap();
    }
    let saved = std::fs::read_to_string(AFTER_COMPACTION).unwrap_or_default();
    assert!(
        saved == now,
        "the context changed: rerun with UPDATE_SNAPSHOTS=1 and review the diff"
    );
    assert!(now.lines().any(|l| l.starts_with("user: ")), "{now}");
}
