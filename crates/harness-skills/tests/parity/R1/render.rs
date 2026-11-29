// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parity vectors for fitting the catalog to its budget: the cases of R1's
//! `codex-rs/ext/skills/src/render_tests.rs` at R1's pinned commit that do
//! not depend on R1's file paths, aliases or sources (Apache-2.0; see
//! THIRD-PARTY-NOTICES.md). The skills are R1's. R1's line ends with where
//! the skill's file is; a line here is the name and the summary. R1 counts
//! a budget in tokens or characters and charges the lines; here the budget
//! is bytes and the whole section is charged.

use harness_skills::catalog::{
    build, cut_chars, load, Catalog, Selection, INTRO, MAX_SUMMARY_CHARS,
};
use harness_skills::{Root, SkillAt, StoredSkill};

fn entry(name: &str, description: &str) -> StoredSkill {
    StoredSkill {
        at: SkillAt {
            root: Root::Bundled,
            folder: name.to_owned(),
        },
        document: format!("---\nname: {name}\ndescription: {description}\n---\n"),
        hash: String::new(),
        pinned: false,
        last_used: None,
    }
}

fn render(entries: &[StoredSkill], bytes: usize) -> Catalog {
    let (skills, refused) = load(entries);
    assert!(refused.is_empty(), "{refused:?}");
    let sources = vec!["bundled".to_owned()];
    build(
        skills,
        &Selection {
            sources: &sources,
            kits: &[],
            entries: usize::MAX,
            bytes,
        },
    )
}

// R1: omission_notice_follows_render_policy_and_is_charged_to_catalog_budget.
#[test]
fn the_omission_line_is_charged_to_the_budget() {
    let entries: Vec<StoredSkill> = (0..20)
        .map(|i| {
            entry(
                &format!("skill-{i:02}"),
                "A description long enough to put the catalog under budget pressure.",
            )
        })
        .collect();
    let budget = INTRO.len() + 100;
    let text = render(&entries, budget).text.unwrap();
    assert!(text.contains(" more: find them with skill_search."));
    assert!(text.len() <= budget, "{}", text.len());
}

// R1: character_fallback_counts_multibyte_metadata_by_characters. Two
// skills with the longest summary of wide characters fit a budget that
// holds them, and nothing is left out.
#[test]
fn wide_characters_are_counted_and_cut_whole() {
    let description = "\u{1f4a1}".repeat(MAX_SUMMARY_CHARS);
    let entries = [
        entry("multibyte-one", &description),
        entry("multibyte-two", &description),
    ];
    let c = render(&entries, 8000);
    let text = c.text.unwrap();
    assert!(text.contains("multibyte-one") && text.contains("multibyte-two"));
    assert!(!text.contains(" more: "));
    // Under pressure a summary is cut between characters, never inside one.
    let tight = render(&entries, INTRO.len() + 80).text.unwrap();
    assert!(tight.len() <= INTRO.len() + 80);
    assert!(tight.contains("- multibyte-one: \u{1f4a1}"));
}

// R1: catalog_report_counts_partial_description_truncation. A budget with
// room for four characters of the description shows exactly those.
#[test]
fn a_description_is_cut_to_what_fits() {
    let entries = [entry("partial", "abcdefghij")];
    let line = "\n- partial: abcd";
    let c = render(&entries, INTRO.len() + line.len());
    assert_eq!(c.text.unwrap(), format!("{INTRO}{line}"));
    assert_eq!(c.listed, ["partial"]);
}

// R1: catalog_emits_omission_marker_when_every_minimum_skill_line_exceeds_budget
// and catalog_preserves_report_when_no_fragment_fits_budget. R1 can show
// an omission line alone; here a catalog with no skill on it is no
// catalog, so nothing is offered.
#[test]
fn when_not_one_name_fits_there_is_no_catalog() {
    let name = "x".repeat(64);
    let entries = [entry(&name, &"x".repeat(MAX_SUMMARY_CHARS))];
    assert_eq!(render(&entries, INTRO.len() + 20), Catalog::default());
    assert_eq!(render(&entries, 1), Catalog::default());
    // The name alone fits: the summary goes first.
    let c = render(&entries, INTRO.len() + 3 + name.len());
    assert_eq!(c.text.unwrap(), format!("{INTRO}\n- {name}"));
}

// R1: edits_beyond_the_catalog_description_cap_keep_the_same_fingerprint,
// for the cut itself: a description over the cap keeps the cap less three
// characters and ends in `...`. R1's cap is 1024; the design's is 160.
#[test]
fn a_summary_over_the_cap_ends_in_dots() {
    let long = "d".repeat(MAX_SUMMARY_CHARS + 40);
    let cut = cut_chars(&long, MAX_SUMMARY_CHARS);
    assert_eq!(cut.chars().count(), MAX_SUMMARY_CHARS);
    assert_eq!(cut, format!("{}...", "d".repeat(MAX_SUMMARY_CHARS - 3)));
    let at_cap = "d".repeat(MAX_SUMMARY_CHARS);
    assert_eq!(cut_chars(&at_cap, MAX_SUMMARY_CHARS), at_cap);
    let (skills, _) = load(&[entry("long", &long)]);
    assert_eq!(skills[0].summary, cut);
}

// R1: the round-robin of `allocate_description_chars` ("no skill
// monopolizes the remaining budget"), as its tests under pressure show it.
#[test]
fn a_tight_budget_is_shared_in_turn() {
    let entries = [entry("aa", &"a".repeat(50)), entry("bb", &"b".repeat(50))];
    let names = "\n- aa\n- bb".len();
    // Room for both names, both `: ` and seven characters.
    let c = render(&entries, INTRO.len() + names + 4 + 7);
    assert_eq!(c.text.unwrap(), format!("{INTRO}\n- aa: aaaa\n- bb: bbb"));
}
