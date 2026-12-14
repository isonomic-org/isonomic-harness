// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The request check: what makes a model request well formed, on hand-made
//! requests and on every request the committed fixtures rebuild.

use harness_core::*;
use harness_log::check::{check_request, TAG_RULES};
use harness_log::*;
use harness_testkit::fixtures;
use std::collections::BTreeMap;

fn request(messages: Vec<Message>) -> ModelRequest {
    ModelRequest {
        model: "test".into(),
        params: Params {
            max_output_tokens: 256,
            reasoning: Reasoning::Off,
            options: BTreeMap::new(),
        },
        system: "You help.".into(),
        messages,
        tools: Vec::new(),
        prefill: false,
        privacy: Vec::new(),
        redacted: Vec::new(),
        as_of: 0,
        hints: Default::default(),
    }
}

fn user(text: &str) -> Message {
    Message {
        role: Role::User,
        content: vec![Part::Text { text: text.into() }],
    }
}

fn calls(ids: &[(&str, &str)]) -> Message {
    let content = ids
        .iter()
        .map(|(id, tool)| Part::ToolCall {
            call: CallId::from(*id),
            tool: (*tool).into(),
            input: Value::object::<&str>([]),
        })
        .collect();
    Message {
        role: Role::Assistant,
        content,
    }
}

fn results(ids: &[&str]) -> Message {
    let content = ids
        .iter()
        .map(|id| Part::ToolResult {
            call: CallId::from(*id),
            outcome: ToolOutcome::Ok,
            content: vec![Part::Text {
                text: "done".into(),
            }],
        })
        .collect();
    Message {
        role: Role::Tool,
        content,
    }
}

fn memory() -> Part {
    Part::MemoryRef {
        id: MemoryId::from("mem_1"),
        revision: 1,
        hash: "0123456789abcdef".into(),
    }
}

// T-EVL-03-1
#[test]
fn check_request_reports_orphan_result() {
    let req = request(vec![user("hi"), results(&["c_9"])]);
    assert_eq!(check_request(&req, false), ["orphan result c_9"]);
}

// T-EVL-03-2
#[test]
fn check_request_reports_call_without_result() {
    let req = request(vec![
        user("hi"),
        calls(&[("c_1", "now"), ("c_2", "now")]),
        results(&["c_1"]),
        user("and?"),
    ]);
    assert_eq!(check_request(&req, false), ["call c_2 has no result"]);
}

/// Committed fixtures scripted without the preset's system text: their
/// requests have an empty system text and nothing else wrong. The files
/// keep their bytes; a fixture leaves this list when it is rewritten.
const NO_SYSTEM_TEXT: &[&str] = &[
    "kits-browser",
    "kits-files-read",
    "kits-files-write",
    "kits-offer",
    "kits-shell",
    "kits-web",
    "memory",
];

// T-EVL-03-3
#[test]
fn every_fixture_request_is_well_formed() {
    let mut checked = 0;
    for f in fixtures::all() {
        if !f.committed {
            continue;
        }
        let exempt = NO_SYSTEM_TEXT.contains(&f.name);
        let mut empty_system = 0;
        for (step, req) in all_requests(&f.events) {
            let mut violations = check_request(&req, false);
            if exempt {
                let before = violations.len();
                violations.retain(|v| v != "empty system text");
                empty_system += before - violations.len();
            }
            assert!(violations.is_empty(), "{} {step}: {violations:?}", f.name);
            checked += 1;
        }
        assert_eq!(exempt, empty_system > 0, "{}: the list is stale", f.name);
    }
    assert!(checked > 100, "{checked} requests");
}

// T-EVL-03-4
#[test]
fn check_request_requires_the_memory_tag() {
    let mut req = request(vec![Message {
        role: Role::User,
        content: vec![memory(), Part::Text { text: "hi".into() }],
    }]);
    assert_eq!(check_request(&req, false), ["untagged memory"]);
    req.privacy.push(PrivacyTag::ContainsMemory);
    assert!(check_request(&req, false).is_empty());
    // A reference inside a tool result needs the tag as well.
    let mut req = request(vec![user("recall"), calls(&[("c_1", "memory_search")])]);
    req.messages.push(Message {
        role: Role::Tool,
        content: vec![Part::ToolResult {
            call: CallId::from("c_1"),
            outcome: ToolOutcome::Ok,
            content: vec![memory()],
        }],
    });
    assert_eq!(check_request(&req, false), ["untagged memory"]);
    assert_eq!(TAG_RULES.len(), 1);
    assert_eq!(TAG_RULES[0].tag, PrivacyTag::ContainsMemory);
    assert_eq!(TAG_RULES[0].label, "memory");
}

#[test]
fn violations_come_in_rule_order() {
    let mut req = request(vec![
        user("hi"),
        calls(&[("c_1", "now"), ("c_1", ""), ("c_2", "now")]),
        results(&["c_2", "c_2", "c_7"]),
        user("more"),
    ]);
    req.system.clear();
    req.prefill = true;
    req.privacy.clear();
    req.messages[0].content.push(memory());
    assert_eq!(
        check_request(&req, false),
        [
            "empty system text",
            "orphan result c_7",
            "call c_1 has no result",
            "call c_2 has 2 results",
            "duplicate call c_1",
            "call c_1 has no tool name",
            "untagged memory",
            "prefill without assistant",
        ]
    );
}

#[test]
fn a_resumed_request_may_end_on_calls_without_results() {
    let req = request(vec![user("hi"), calls(&[("c_1", "now")])]);
    assert_eq!(check_request(&req, false), ["call c_1 has no result"]);
    assert!(check_request(&req, true).is_empty());
    // Only the last assistant message is exempt.
    let req = request(vec![
        user("hi"),
        calls(&[("c_1", "now")]),
        user("again"),
        calls(&[("c_2", "now")]),
    ]);
    assert_eq!(check_request(&req, true), ["call c_1 has no result"]);
    // A result before its call is an orphan; a prefill ends on the reply.
    let mut req = request(vec![results(&["c_3"]), calls(&[("c_3", "now")])]);
    req.prefill = true;
    assert_eq!(
        check_request(&req, true),
        ["orphan result c_3"],
        "the call has no result after it, but it is exempt"
    );
}

/// Every request of every session of a log.
fn all_requests(events: &[SessionEvent]) -> Vec<(StepId, ModelRequest)> {
    let mut own: BTreeMap<SessionId, Vec<SessionEvent>> = BTreeMap::new();
    for e in events {
        own.entry(e.session.clone()).or_default().push(e.clone());
    }
    let mut out = Vec::new();
    for (id, log) in &own {
        let parent = log.iter().find_map(|e| match &e.event {
            Event::Forked(f) => Some(f.from.clone()),
            _ => None,
        });
        let full = match parent {
            Some(p) => resolve_fork(&own[&p], log).expect("the fork point is in the parent"),
            None => log.clone(),
        };
        for e in full.iter().filter(|e| &e.session == id) {
            if let (Event::StepStart(_), Some(step)) = (&e.event, &e.step) {
                out.push((step.clone(), request_for(&full, step).expect("derives")));
            }
        }
    }
    out
}
