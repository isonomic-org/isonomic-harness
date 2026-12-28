// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::access::Scope;
use crate::display::display_capable;
use crate::kinds::{Concurrency, Effect, ScopeKind, ToolKind};
use crate::value::Value;

fn spec(name: &str, scope: ScopeKind, effects: Vec<Effect>) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: String::new(),
        input_schema: Value::Null,
        kind: ToolKind::Engine,
        effects,
        concurrency: Concurrency::Parallel,
        scope: Some(scope),
    }
}

fn held(effect: Effect, kind: ScopeKind) -> HeldGrant {
    HeldGrant {
        effect,
        scope: Scope {
            kind,
            id: "x".into(),
            label: "X".into(),
        },
        ask_first: false,
    }
}

const PROFILES: [Option<Profile>; 5] = [
    None,
    Some(Profile::Low),
    Some(Profile::Intel),
    Some(Profile::Standard),
    Some(Profile::High),
];

#[test]
fn the_skill_budget_reads_as_the_design() {
    let row = |p: Option<Profile>, model: &str, tools: bool| {
        let o = offer(p.as_ref(), model, tools);
        (o.skill_entries, o.skill_bytes)
    };
    assert_eq!(row(None, "local:default", true), (0, 0));
    assert_eq!(row(Some(Profile::Low), "local:default", true), (0, 0));
    let unknown = Some(Profile::Other("tiny".into()));
    assert_eq!(row(unknown, "local:default", true), (0, 0));
    assert_eq!(row(Some(Profile::Intel), "local:default", true), (8, 600));
    assert_eq!(
        row(Some(Profile::Standard), "local:default", true),
        (24, 2048)
    );
    assert_eq!(row(Some(Profile::High), "local:default", true), (48, 4096));
    for p in PROFILES {
        assert_eq!(row(p.clone(), SMALLEST_MODEL, true), (0, 0));
        assert_eq!(row(p, "local:default", false), (0, 0));
    }
}

#[test]
fn the_table_reads_as_the_design() {
    let row = |p: Option<Profile>| {
        let o = offer(p.as_ref(), "local:default", true);
        (o.display_tools, o.kit_tools, o.result_cap)
    };
    assert_eq!(row(None), (0, 0, None));
    assert_eq!(row(Some(Profile::Low)), (0, 0, None));
    assert_eq!(row(Some(Profile::Other("tiny".into()))), (0, 0, None));
    assert_eq!(row(Some(Profile::Intel)), (5, 4, Some(2048)));
    assert_eq!(row(Some(Profile::Standard)), (5, 12, Some(8192)));
    assert_eq!(row(Some(Profile::High)), (5, 20, Some(16384)));
    // Nothing is offered; only the typed text kept follows the profile.
    let nothing = |o: Offer| Offer {
        keep_user_tokens: Offer::NONE.keep_user_tokens,
        ..o
    };
    for p in PROFILES {
        assert_eq!(
            nothing(offer(p.as_ref(), SMALLEST_MODEL, true)),
            Offer::NONE
        );
        assert_eq!(
            nothing(offer(p.as_ref(), "local:default", false)),
            Offer::NONE
        );
    }
}

#[test]
fn intel_trim_threshold_follows_result_cap() {
    let rule = |p: Profile| offer(Some(&p), "local:default", true).trim(8_192, 2_048, 1_024);
    let intel = rule(Profile::Intel);
    assert_eq!(
        (intel.over_bytes, intel.head_bytes, intel.tail_bytes),
        (1_024, 512, 256)
    );
    let standard = rule(Profile::Standard);
    assert_eq!(
        (
            standard.over_bytes,
            standard.head_bytes,
            standard.tail_bytes
        ),
        (4_096, 2_048, 1_024)
    );
    // A cap of at least twice the threshold, or none: the preset's own.
    for p in [Profile::High, Profile::Low] {
        let r = rule(p);
        assert_eq!(
            (r.over_bytes, r.head_bytes, r.tail_bytes),
            (8_192, 2_048, 1_024)
        );
    }
}

#[test]
fn typed_text_kept_follows_the_profile() {
    let keep = |p: Option<Profile>, model: &str| offer(p.as_ref(), model, true).keep_user_tokens;
    assert_eq!(keep(Some(Profile::Intel), "local:default"), 600);
    assert_eq!(keep(Some(Profile::Intel), SMALLEST_MODEL), 600);
    assert_eq!(keep(Some(Profile::Standard), "local:default"), 2_000);
    assert_eq!(keep(Some(Profile::Low), "local:default"), 2_000);
    assert_eq!(keep(Some(Profile::High), "local:default"), 4_000);
    assert_eq!(keep(None, "local:default"), 4_000);
}

#[test]
fn display_capable_is_the_table() {
    for p in PROFILES {
        for model in ["local:default", SMALLEST_MODEL, "local:large"] {
            let want = offer(p.as_ref(), model, true).display_tools > 0;
            assert_eq!(display_capable(p.as_ref(), model), want);
        }
    }
}

fn files() -> Vec<ToolSpec> {
    use Effect::*;
    vec![
        spec("list_dir", ScopeKind::Folder, vec![ReadsPrivateData]),
        spec("write_file", ScopeKind::Folder, vec![ModifiesData]),
        spec("read_url", ScopeKind::Web, vec![IngestsUntrustedContent]),
        spec("page_act", ScopeKind::Site, vec![ActsOutward]),
        spec("run_command", ScopeKind::Folder, vec![ExecutesCode]),
    ]
}

fn cands(specs: &[ToolSpec]) -> Vec<KitCandidate<'_>> {
    let kit = |n: &str| match n {
        "read_url" | "page_act" => "web",
        "run_command" => "shell",
        _ => "files",
    };
    specs
        .iter()
        .map(|s| KitCandidate {
            spec: s,
            kit: kit(&s.name),
            core: matches!(s.name.as_str(), "list_dir" | "read_url" | "run_command"),
        })
        .collect()
}

#[test]
fn no_grant_no_tool_and_core_first() {
    let specs = files();
    let c = cands(&specs);
    let kits: Vec<String> = ["files", "web"].map(String::from).to_vec();
    assert!(admit(&kits, &c, &[], 20).is_empty());
    let read = [held(Effect::ReadsPrivateData, ScopeKind::Folder)];
    assert_eq!(admit(&kits, &c, &read, 20), ["list_dir"]);
    let all = [
        held(Effect::ReadsPrivateData, ScopeKind::Folder),
        held(Effect::ModifiesData, ScopeKind::Folder),
        held(Effect::IngestsUntrustedContent, ScopeKind::Web),
        held(Effect::ActsOutward, ScopeKind::Site),
        held(Effect::ExecutesCode, ScopeKind::Folder),
    ];
    assert_eq!(
        admit(&kits, &c, &all, 20),
        ["list_dir", "read_url", "write_file", "page_act"]
    );
    assert_eq!(admit(&kits, &c, &all, 2), ["list_dir", "read_url"]);
    let web_first: Vec<String> = ["web", "files"].map(String::from).to_vec();
    assert_eq!(
        admit(&web_first, &c, &all, 3),
        ["read_url", "list_dir", "page_act"]
    );
}

/// Invariant 5: the offered tools are always inside the preset's kits, the
/// app's grants and the budget.
#[test]
fn the_offer_stays_inside_kits_grants_and_budget() {
    let specs = files();
    let c = cands(&specs);
    let pool = [
        held(Effect::ReadsPrivateData, ScopeKind::Folder),
        held(Effect::ModifiesData, ScopeKind::Folder),
        held(Effect::IngestsUntrustedContent, ScopeKind::Web),
        held(Effect::ActsOutward, ScopeKind::Site),
        held(Effect::ExecutesCode, ScopeKind::Folder),
    ];
    let kit_sets: [&[&str]; 4] = [
        &[],
        &["files"],
        &["web", "files"],
        &["shell", "web", "files"],
    ];
    for mask in 0u32..32 {
        let h: Vec<HeldGrant> = (0..5)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| pool[i].clone())
            .collect();
        for ks in kit_sets {
            let kits: Vec<String> = ks.iter().map(|s| s.to_string()).collect();
            for budget in 0..6 {
                let got = admit(&kits, &c, &h, budget);
                assert!(got.len() <= budget);
                for name in &got {
                    let cand = c.iter().find(|x| &x.spec.name == name).unwrap();
                    assert!(kits.iter().any(|k| k == cand.kit));
                    let e = grant_effect(cand.spec.scope.as_ref(), &cand.spec.effects).unwrap();
                    assert!(h.iter().any(|g| g.effect == e));
                }
            }
        }
    }
}

fn every_grant() -> Vec<HeldGrant> {
    vec![
        held(Effect::ReadsPrivateData, ScopeKind::Folder),
        held(Effect::ModifiesData, ScopeKind::Folder),
        held(Effect::IngestsUntrustedContent, ScopeKind::Web),
        held(Effect::ActsOutward, ScopeKind::Site),
        held(Effect::ExecutesCode, ScopeKind::Folder),
    ]
}

// T-TLS-04-1
#[test]
fn admit_never_exceeds_filters_or_count() {
    let mut specs = files();
    let mut plain = spec("todo", ScopeKind::Folder, vec![]);
    plain.scope = None;
    specs.push(plain);
    specs.push(spec("now", ScopeKind::Other("session".into()), vec![]));
    let mut c = cands(&specs);
    c[5].kit = "files";
    c[6].kit = "web";
    let pool = every_grant();
    for mask in 0u32..32 {
        let h: Vec<HeldGrant> = (0..5)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| pool[i].clone())
            .collect();
        for budget in [0, 1, 4, 12, 20] {
            let kits: Vec<String> = ["files", "web", "shell"].map(String::from).to_vec();
            let got = admit_split(&kits, &c, &h, budget);
            assert!(got.offered.len() <= budget);
            for name in got.offered.iter().chain(&got.left_out) {
                let cand = c.iter().find(|x| &x.spec.name == name).unwrap();
                match grant_effect(cand.spec.scope.as_ref(), &cand.spec.effects) {
                    Some(e) => assert!(h.iter().any(|g| g.effect == e)),
                    None => assert!(matches!(name.as_str(), "todo" | "now")),
                }
            }
            // Rule 4.3: no scope, or a kind with no grant, always passes.
            let all: Vec<&String> = got.offered.iter().chain(&got.left_out).collect();
            assert!(all.iter().any(|n| *n == "todo") && all.iter().any(|n| *n == "now"));
        }
    }
}

// T-TLS-04-2
#[test]
fn left_out_set_is_filtered_candidates_minus_admitted() {
    let specs = files();
    let c = cands(&specs);
    let kits: Vec<String> = ["files", "web", "shell"].map(String::from).to_vec();
    let all = every_grant();
    let wide = admit_split(&kits, &c, &all, 20);
    assert!(wide.left_out.is_empty());
    for budget in 0..=wide.offered.len() {
        let got = admit_split(&kits, &c, &all, budget);
        assert_eq!(got.offered, wide.offered[..budget]);
        assert_eq!(got.left_out, wide.offered[budget..]);
        assert_eq!(got.offered, admit(&kits, &c, &all, budget));
    }
    // A tool that failed a filter is neither offered nor findable.
    let read = [held(Effect::ReadsPrivateData, ScopeKind::Folder)];
    let got = admit_split(&kits, &c, &read, 0);
    assert_eq!(got.left_out, ["list_dir"]);
}

#[test]
fn the_agent_rows_follow_the_profile() {
    let row = |p: Option<Profile>| {
        let o = offer(p.as_ref(), "local:default", true);
        (o.helpers, o.helper_wall_ms, o.open_items_chars)
    };
    assert_eq!(row(Some(Profile::Intel)), (1, 1_800_000, 400));
    assert_eq!(row(Some(Profile::Standard)), (2, 600_000, 1000));
    assert_eq!(row(Some(Profile::High)), (2, 600_000, 1000));
    assert_eq!(row(Some(Profile::Low)), (0, 0, 0));
    assert_eq!(row(None), (0, 0, 0));
}

#[path = "offer_tests/bytes.rs"]
mod bytes_tests;

#[path = "offer_tests/kits2.rs"]
mod kits2_tests;
