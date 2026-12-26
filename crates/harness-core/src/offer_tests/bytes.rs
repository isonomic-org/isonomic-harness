// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::bytes::*;
use super::super::left_out::*;
use super::super::*;
use crate::access::{HeldGrant, Scope};
use crate::kinds::{Concurrency, Effect, ScopeKind, ToolKind};
use crate::kits::{runtime_spec_bytes, KitField, KitSpec, BROWSER_SPECS, FILES_SPECS, WEB_SPECS};
use crate::shell::SHELL_SPECS;

/// A small seeded generator for the property tests.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }
}

const fn f(name: &'static str, description: &'static str, required: bool) -> KitField {
    KitField {
        name,
        kind: "string",
        description,
        required,
    }
}

fn plain(name: &'static str, description: &'static str, fields: &'static [KitField]) -> KitSpec {
    KitSpec {
        kit: "files",
        name,
        description,
        fields,
        effects: &[],
        concurrency: Concurrency::Parallel,
        scope: ScopeKind::Folder,
        core: false,
        since_revision: 1,
    }
}

// T-TLS-05-1
#[test]
fn spec_bytes_is_name_description_and_compact_schema() {
    const FIELDS: &[KitField] = &[
        f("query", "What you want to do", true),
        f("use", "A tool name from a result", false),
    ];
    let s = plain(
        "find_tool",
        "Find a tool you do not have yet; give use to add one by name.",
        FIELDS,
    );
    assert_eq!(spec_bytes(&s.tool_spec()), 251);
}

// T-TLS-05-2
#[test]
fn spec_at_field_maxima_is_over_the_limit() {
    const D: &str = "0123456789012345678901234567890123456789";
    const FIELDS: &[KitField] = &[
        f("f0f0f0", D, true),
        f("f1f1f1", D, true),
        f("f2f2f2", D, true),
        f("f3f3f3", D, true),
    ];
    let name = "abcdefghijklmnopqrstuvwx";
    let description: &'static str = Box::leak("d".repeat(140).into_boxed_str());
    let s = plain(
        Box::leak(name.to_owned().into_boxed_str()),
        description,
        FIELDS,
    );
    let spec = s.tool_spec();
    assert_eq!(spec_bytes(&spec), 581);
    assert_eq!(check_spec(&spec, SPEC_MAX), Err(581));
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

// T-TLS-05-4
#[test]
fn offered_specs_fit_spec_bytes_on_every_profile() {
    let all: Vec<&KitSpec> = FILES_SPECS
        .iter()
        .chain(SHELL_SPECS)
        .chain(WEB_SPECS)
        .chain(BROWSER_SPECS)
        .collect();
    let specs: Vec<ToolSpec> = all.iter().map(|k| k.tool_spec()).collect();
    let grants = [
        held(Effect::ReadsPrivateData, ScopeKind::Folder),
        held(Effect::ModifiesData, ScopeKind::Folder),
        held(Effect::ExecutesCode, ScopeKind::Folder),
        held(Effect::IngestsUntrustedContent, ScopeKind::Web),
        held(Effect::ActsOutward, ScopeKind::Site),
    ];
    let kit_names = ["files", "shell", "web", "browser"];
    for p in [Profile::Intel, Profile::Standard, Profile::High] {
        let o = offer(Some(&p), "local:default", true);
        for kits_mask in 1u32..16 {
            for grant_mask in 0u32..32 {
                let kits: Vec<String> = (0..4)
                    .filter(|i| kits_mask & (1 << i) != 0)
                    .map(|i| kit_names[i].to_owned())
                    .collect();
                let held: Vec<HeldGrant> = (0..5)
                    .filter(|i| grant_mask & (1 << i) != 0)
                    .map(|i| grants[i].clone())
                    .collect();
                let cands: Vec<KitCandidate<'_>> = all
                    .iter()
                    .zip(&specs)
                    .map(|(k, spec)| KitCandidate {
                        spec,
                        kit: k.kit,
                        core: k.core,
                    })
                    .collect();
                let admitted = admit(&kits, &cands, &held, o.kit_tools);
                let bytes: Vec<ByteCandidate<'_>> = specs
                    .iter()
                    .filter(|s| admitted.contains(&s.name))
                    .map(|spec| ByteCandidate {
                        spec,
                        class: ByteClass::Kit,
                    })
                    .collect();
                let find = runtime_spec_bytes("find_tool");
                let got = fit(&bytes, o.spec_bytes, find);
                let mut sum: usize = specs
                    .iter()
                    .filter(|s| got.offered.contains(&s.name))
                    .map(spec_bytes)
                    .sum();
                if got.find_tool {
                    sum += find;
                }
                assert!(sum <= o.spec_bytes, "{p:?} {kits:?}: {sum}");
            }
        }
    }
}

fn names(list: &[&'static str]) -> Vec<LeftOut<'static>> {
    list.iter()
        .map(|n| LeftOut {
            name: n,
            summary: Some("A description that the intel line leaves out."),
        })
        .collect()
}

// T-TLS-19-1
#[test]
fn left_out_line_on_intel_is_names_only_within_240_bytes() {
    let tools = names(&["write_file", "edit_file", "move_path", "trash_path"]);
    assert_eq!(
        left_out_line(&tools, LINE_SMALL, false).as_deref(),
        Some("More tools through find_tool: write_file, edit_file, move_path, trash_path.")
    );
    assert_eq!(left_out_line(&[], LINE_SMALL, false), None);
}

// T-TLS-19-2
#[test]
fn left_out_line_never_exceeds_its_budget() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..400 {
        let n = 1 + rng.below(60) as usize;
        let owned: Vec<String> = (0..n)
            .map(|i| {
                let len = 2 + rng.below(23) as usize;
                let mut s = format!("t{i}_");
                while s.len() < len {
                    s.push('x');
                }
                s.truncate(len.max(s.len().min(24)));
                s
            })
            .collect();
        let tools: Vec<LeftOut<'_>> = owned
            .iter()
            .map(|n| LeftOut {
                name: n,
                summary: Some("Does a thing with a file, and then some more words follow."),
            })
            .collect();
        for (budget, summaries) in [(LINE_SMALL, false), (LINE_LARGE, true)] {
            let line = left_out_line(&tools, budget, summaries).unwrap();
            assert!(line.len() <= budget, "{line}");
            let shown = owned.iter().filter(|n| line.contains(n.as_str())).count();
            if line.ends_with(" more.") {
                let dropped = n - line.matches(", ").count().min(n);
                assert!(line.contains(" and "), "{line}");
                assert!(dropped > 0);
                let tail = line.rsplit(" and ").next().unwrap();
                let more: usize = tail.trim_end_matches(" more.").parse().unwrap();
                assert!(more + shown >= n, "{line}");
            }
        }
    }
}

#[test]
fn fit_holds_back_room_for_find_tool() {
    let mk = |name: &str, n: usize| ToolSpec {
        name: name.into(),
        description: "d".repeat(n),
        input_schema: crate::value::Value::Null,
        kind: ToolKind::Engine,
        effects: Vec::new(),
        concurrency: Concurrency::Parallel,
        scope: None,
    };
    let (a, b, c) = (mk("a", 95), mk("b", 95), mk("c", 45));
    let cands = [
        ByteCandidate {
            spec: &a,
            class: ByteClass::Kit,
        },
        ByteCandidate {
            spec: &b,
            class: ByteClass::KitCore,
        },
        ByteCandidate {
            spec: &c,
            class: ByteClass::Client,
        },
    ];
    // Each is its name, its description and "null": 100, 100 and 50.
    let all = fit(&cands, 250, 60);
    assert_eq!(all.offered, ["b", "a", "c"]);
    assert!(!all.find_tool);
    let some = fit(&cands, 200, 60);
    assert_eq!(
        (some.offered, some.left_out),
        (vec!["b".to_owned()], vec!["a".to_owned(), "c".to_owned()])
    );
    assert!(some.find_tool);
    assert_eq!(fit(&cands, 0, 60).offered.len(), 3);
    assert_eq!(allowance(2_048, 6_144, 6_144), 256);
    assert_eq!(allowance(2_048, 6_144, 1_000), 2_048);
}
