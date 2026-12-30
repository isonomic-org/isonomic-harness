// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The block rebuilt from the log and filled: a deleted entry's line
//! reads `[memory deleted]`, the others their text, and the unfilled
//! request never changes, so a deletion is never a replay mismatch.

use harness_core::memory::{Resolved, BLOCK_HEADING};
use harness_core::*;
use harness_log::memory::{fill, refs};
use harness_log::*;
use harness_testkit::fixtures;
use harness_testkit::fixtures::memory_block::TEXTS;

/// The fixture's last session, which reads the block.
fn reader(name: &str) -> Vec<SessionEvent> {
    let all = fixtures::by_name(name).expect("a fixture").events;
    let last = all.last().expect("events").session.clone();
    all.into_iter().filter(|e| e.session == last).collect()
}

fn reply_steps(events: &[SessionEvent]) -> Vec<StepId> {
    events
        .iter()
        .filter_map(|e| match &e.event {
            Event::StepStart(s) if s.purpose == Purpose::Reply => e.step.clone(),
            _ => None,
        })
        .collect()
}

fn texts(req: &ModelRequest) -> String {
    fn walk(parts: &[Part], out: &mut String) {
        for p in parts {
            match p {
                Part::Text { text } => out.push_str(text),
                Part::ToolResult { content, .. } => walk(content, out),
                _ => {}
            }
        }
    }
    let mut out = String::new();
    for m in &req.messages {
        walk(&m.content, &mut out);
    }
    out
}

// T-MEM-04-2
#[test]
fn replay_redacts_deleted_memory_in_context_block() {
    let events = reader("memory-forget");
    // The step after the search: the block and the search result.
    let step = &reply_steps(&events)[1];
    let unfilled = request_for(&events, step).unwrap();
    let placed = refs(&unfilled);
    let ids: Vec<&str> = placed.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["m_3", "m_4"]);
    // The resolver has m_3 deleted and m_4 kept.
    let answers = [Resolved::Deleted, Resolved::Text(TEXTS[3].1.into())];
    let mut req = unfilled.clone();
    let filled = fill(&mut req, &answers);
    assert_eq!((filled.shown, filled.deleted, filled.withheld), (1, 1, 0));
    let text = texts(&req);
    let want = format!("{BLOCK_HEADING}\n- [memory deleted]\n- {}\n", TEXTS[3].1);
    assert!(text.contains(&want), "{text}");
    assert_eq!(req.privacy, vec![PrivacyTag::ContainsMemory]);
    // The search result's lines fill the same way.
    assert!(
        text.contains("m_3 | user | 2026-11-14 | [memory deleted]"),
        "{text}"
    );
    // Rebuilt again, the unfilled request is the same bytes: no mismatch.
    assert_eq!(
        request_for(&events, step).unwrap().bytes(),
        unfilled.bytes()
    );
}

#[test]
fn withheld_memory_shows_no_text_and_no_memory_tag() {
    let events = reader("memory-forget");
    let step = &reply_steps(&events)[0];
    let mut req = request_for(&events, step).unwrap();
    let filled = fill(&mut req, &[Resolved::Withheld, Resolved::Withheld]);
    assert_eq!((filled.shown, filled.withheld), (0, 2));
    let text = texts(&req);
    assert!(text.contains("- [memory withheld]\n"), "{text}");
    assert!(!text.contains(TEXTS[2].1));
    assert!(!req.privacy.contains(&PrivacyTag::ContainsMemory));
}
