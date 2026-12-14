// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fixture change ledger: every committed fixture's bytes are
//! explained by its last entry, the re-run skip list is well formed, and
//! the newest fixture is valid and round-trips.

use harness_core::{LogHeader, SessionEvent};
use harness_testkit::ledger::{check_ledger, check_rerun_list, parse_ledger, Entry};
use harness_testkit::{fixtures, schema_check};
use serde_json::json;

const LEDGER: &str = include_str!("../../../fixtures/CHANGES.json");
const MANIFEST: &str = include_str!("../../../fixtures/MANIFEST.json");
const RERUN: &str = include_str!("../../../fixtures/RERUN.json");
const FAULTS: &str = include_str!("../../../fixtures/faults-model.jsonl");

fn entry(fixture: &str, digest: &str, reason: &str) -> Entry {
    Entry {
        fixture: fixture.into(),
        digest: digest.into(),
        release: "0.1.0".into(),
        reason: reason.into(),
    }
}

fn manifest(rows: &[(&str, &str, bool)]) -> serde_json::Value {
    let rows: Vec<_> = rows
        .iter()
        .map(|(name, digest, committed)| {
            json!({"name": name, "fnv1a64": digest, "committed": committed})
        })
        .collect();
    json!({ "fixtures": rows })
}

// T-EVL-05-1
#[test]
fn unrecorded_fixture_change_fails() {
    let manifest = manifest(&[("approval", "bd50c1776106430e", true)]);
    let ledger = [
        entry("approval", "bd50c1776106430e", "new"),
        entry("approval", "0000000000000000", "a later change"),
    ];
    assert_eq!(
        check_ledger(&manifest, &ledger),
        ["approval changed but its last ledger entry has another digest"]
    );
    // The last entry decides: one that records the change clears it.
    let mut ledger = ledger.to_vec();
    ledger.push(entry("approval", "bd50c1776106430e", "put back"));
    assert!(check_ledger(&manifest, &ledger).is_empty());
}

#[test]
fn every_committed_fixture_needs_an_entry_with_a_reason() {
    let manifest = manifest(&[
        ("tool-heavy", "2222222222222222", true),
        ("long-thread", "3333333333333333", false),
        ("chat-basic", "1111111111111111", true),
    ]);
    let mut unexplained = entry("tool-heavy", "2222222222222222", "");
    unexplained.release.clear();
    let ledger = [
        unexplained,
        // A fixture that was removed keeps its entries.
        entry("gone", "4444444444444444", "new"),
    ];
    assert_eq!(
        check_ledger(&manifest, &ledger),
        [
            "chat-basic has no ledger entry",
            "tool-heavy has an entry without a reason",
        ]
    );
    let text = r#"{"entries":[{"fixture":"a","digest":"0123456789abcdef","release":"0.1.0","reason":"new"}]}"#;
    assert_eq!(
        parse_ledger(text),
        Ok(vec![entry("a", "0123456789abcdef", "new")])
    );
    assert!(parse_ledger(r#"{"entries":[{"fixture":"a"}]}"#)
        .unwrap_err()
        .contains("digest"));
    assert!(parse_ledger("[]").is_err());
}

#[test]
fn the_committed_ledger_matches_the_manifest() {
    let ledger = parse_ledger(LEDGER).expect("the ledger parses");
    let manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    assert_eq!(check_ledger(&manifest, &ledger), Vec::<String>::new());
    let committed = manifest["fixtures"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["committed"] == true)
        .count();
    assert!(ledger.len() >= committed);
    assert!(LEDGER.ends_with('\n'));
}

#[test]
fn the_rerun_list_is_well_formed() {
    let names = ["approval", "chat-basic", "tool-heavy"];
    let good = json!({"skip": [{"fixture": "approval", "reason": "an older log"}]});
    assert!(check_rerun_list(&names, &good).is_empty());
    assert!(check_rerun_list(&names, &json!({"skip": []})).is_empty());
    let bad = json!({"skip": [
        {"fixture": "approval", "reason": "an older log"},
        {"fixture": "approval", "reason": "an older log"},
        {"fixture": "missing", "reason": "an older log"},
        {"fixture": "tool-heavy", "reason": ""},
        {"fixture": "chat-basic"},
    ]});
    assert_eq!(
        check_rerun_list(&names, &bad),
        [
            "approval is listed twice",
            "missing is not a fixture",
            "tool-heavy has no reason",
            "chat-basic has no reason",
        ]
    );
    assert_eq!(
        check_rerun_list(&names, &json!({})),
        ["the list has no skip array"]
    );
    // The committed list: well formed, and the newest fixture re-runs.
    let all = fixtures::all();
    let names: Vec<&str> = all.iter().map(|f| f.name).collect();
    let list: serde_json::Value = serde_json::from_str(RERUN).unwrap();
    assert_eq!(check_rerun_list(&names, &list), Vec::<String>::new());
    let listed: Vec<&str> = list["skip"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["fixture"].as_str())
        .collect();
    let reruns = ["faults-model", "summary-prefix", "retry-overflow"];
    assert!(reruns.iter().all(|f| !listed.contains(f)), "{listed:?}");
    assert_eq!(listed.len(), names.len() - reruns.len());
}

// T-EVL-05-2
#[test]
fn the_faults_fixture_validates_and_round_trips() {
    let fixture = fixtures::by_name("faults-model").expect("the fixture");
    assert!(fixture.committed);
    assert!(FAULTS == fixture.jsonl(), "run `cargo xtask fixtures`");
    assert!(FAULTS.len() < 20 * 1024, "{} bytes", FAULTS.len());
    let schema = schema_check::event_schema();
    let mut lines = FAULTS.lines();
    let header: LogHeader = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(header, LogHeader::for_events(&fixture.events));
    let mut types = Vec::new();
    for (n, line) in lines.enumerate() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        if let Err(errors) = schema_check::check(&schema, &value) {
            panic!("line {}: {errors:?}", n + 2);
        }
        let event: SessionEvent = serde_json::from_str(line).unwrap();
        assert_eq!(
            serde_json::to_string(&event).unwrap(),
            line,
            "line {}",
            n + 2
        );
        types.push(event.event.type_name().to_owned());
    }
    let attempts = types.iter().filter(|t| *t == "attempt").count();
    assert_eq!((types.len(), attempts), (46, 6));
}
