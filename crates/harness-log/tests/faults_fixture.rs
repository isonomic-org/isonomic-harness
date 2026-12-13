// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fixture of model faults: every request rebuilds from the log, is
//! well formed, and its digests are the committed ones.

use harness_core::*;
use harness_log::check::check_request;
use harness_log::decode;
use harness_log::history::request_for;

const FILE: &str = include_str!("../../../fixtures/faults-model.jsonl");
const REQUESTS: &str = include_str!("../../../fixtures/REQUESTS.json");

// T-EVL-02-4
#[test]
fn faults_model_fixture_replays() {
    let events = decode(FILE).expect("the fixture decodes").events;
    let mut digests = Vec::new();
    for e in events
        .iter()
        .filter(|e| matches!(e.event, Event::StepStart(_)))
    {
        let step = e.step.clone().expect("a step id");
        let request = request_for(&events, &step).expect("the request rebuilds");
        assert_eq!(check_request(&request, false), Vec::<String>::new());
        digests.push(request.digest());
    }
    assert_eq!(digests.len(), 6);
    let list: serde_json::Value = serde_json::from_str(REQUESTS).unwrap();
    let committed = list["fixtures"]["faults-model"].as_str();
    let combined = future::fnv1a64(digests.join("\n").as_bytes());
    assert_eq!(committed, Some(combined.as_str()));
    // Partial text of a failed attempt never reaches a later request.
    let last = events.iter().rev().find_map(|e| e.step.clone()).unwrap();
    let request = request_for(&events, &last).unwrap();
    let text = serde_json::to_string(&request.messages).unwrap();
    assert!(text.contains("whole") && !text.contains("half"));
}
