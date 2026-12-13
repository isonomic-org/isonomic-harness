// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fixture change ledger: every committed fixture's bytes are
//! explained by its last entry, and the re-run skip list is well formed.

use harness_testkit::ledger::{check_ledger, check_rerun_list, parse_ledger, Entry};
use serde_json::json;

const LEDGER: &str = include_str!("../../../fixtures/CHANGES.json");
const MANIFEST: &str = include_str!("../../../fixtures/MANIFEST.json");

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
}
