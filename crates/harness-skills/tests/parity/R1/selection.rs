// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parity vectors for choosing skills: the cases of R1's
//! `codex-rs/skills/src/selection_tests.rs` and the merge cases of
//! `codex-rs/ext/skills/src/loader/host_merge_tests.rs` at R1's pinned
//! commit that have a meaning here (Apache-2.0; see
//! THIRD-PARTY-NOTICES.md). R1 selects the skills a person mentions in
//! their message, by `$name` or by path; the design has no mentions, and a
//! skill is chosen by name with `skill_view`. So the cases about paths,
//! links and connectors are not ported, and the rest are kept as what
//! they say about names: order, skills that are off, and one name held by
//! two skills. Recorded in docs/kits-deviations.md.

use harness_skills::catalog::{build, load, Selection};
use harness_skills::{Root, SkillAt, StoredSkill};

fn make_skill(root: Root, name: &str, description: &str) -> StoredSkill {
    StoredSkill {
        at: SkillAt {
            root,
            folder: name.to_owned(),
        },
        document: format!("---\nname: {name}\ndescription: {description}\n---\n"),
        hash: String::new(),
        pinned: false,
        last_used: None,
    }
}

fn names(stored: &[StoredSkill], sources: &[&str]) -> Vec<String> {
    let sources: Vec<String> = sources.iter().map(|s| (*s).to_owned()).collect();
    let selection = Selection {
        sources: &sources,
        kits: &[],
        entries: 24,
        bytes: 2048,
    };
    build(load(stored).0, &selection).listed
}

// R1: collect_explicit_skill_mentions_text_respects_skill_order. R1 keeps
// the loaded skills' order whatever order the message names them in; here
// the order is the catalog's, whatever order the store hands skills over.
#[test]
fn the_order_is_the_catalog_s_not_the_caller_s() {
    let alpha = make_skill(Root::Bundled, "alpha-skill", "Alpha");
    let beta = make_skill(Root::Bundled, "beta-skill", "Beta");
    let forward = names(&[alpha.clone(), beta.clone()], &["bundled"]);
    let backward = names(&[beta, alpha], &["bundled"]);
    assert_eq!(forward, ["alpha-skill", "beta-skill"]);
    assert_eq!(backward, forward);
}

// R1: collect_explicit_skill_mentions_rejects_disabled_discovery_path and
// ..._skips_when_linked_path_disabled. A skill that is off is not chosen.
// Here the store hands over only what is on, and a root the preset does
// not use is off for the session.
#[test]
fn a_skill_that_is_off_is_not_chosen() {
    let alpha = make_skill(Root::Personal, "alpha-skill", "Alpha");
    let beta = make_skill(Root::Bundled, "beta-skill", "Beta");
    assert_eq!(names(&[alpha, beta], &["bundled"]), ["beta-skill"]);
}

// R1: collect_explicit_skill_mentions_dedupes_by_path, and host_merge's
// overlapping_plugin_roots_keep_one_canonical_skill. One skill reached
// twice is one skill.
#[test]
fn one_skill_handed_over_twice_is_listed_once() {
    let alpha = make_skill(Root::Bundled, "alpha-skill", "Alpha");
    assert_eq!(
        names(&[alpha.clone(), alpha], &["bundled"]),
        ["alpha-skill"]
    );
}

// R1: collect_explicit_skill_mentions_skips_ambiguous_name, and
// host_merge's same_name_skills_preserve_native_path_order. R1 leaves out
// a plain name two skills share; the design settles it instead: personal
// wins over app, and app over bundled.
#[test]
fn one_name_in_two_roots_goes_to_the_higher_root() {
    let stored = [
        make_skill(Root::Bundled, "demo-skill", "From the bundle"),
        make_skill(Root::Personal, "demo-skill", "From the person"),
        make_skill(Root::App, "demo-skill", "From the app"),
    ];
    let (skills, _) = load(&stored);
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].at.root, Root::Personal);
    assert_eq!(skills[0].description, "From the person");
    let (skills, _) = load(&stored[..1]);
    assert_eq!(skills[0].at.root, Root::Bundled);
    let app_over_bundled = [stored[0].clone(), stored[2].clone()];
    assert_eq!(load(&app_over_bundled).0[0].at.root, Root::App);
}

// R1: host_merge's preserves_plugin_skill_errors. A skill that cannot be
// read is reported and does not hide the ones that can.
#[test]
fn a_skill_that_cannot_be_read_is_reported_and_the_rest_load() {
    let mut broken = make_skill(Root::Bundled, "broken", "x");
    broken.document = "---\nname: broken\n---\n".into();
    let good = make_skill(Root::Bundled, "good", "Good");
    let (skills, refused) = load(&[broken, good]);
    assert_eq!(skills.len(), 1);
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].at.folder, "broken");
    assert_eq!(
        refused[0].reasons,
        ["the required field `description` is missing"]
    );
}
