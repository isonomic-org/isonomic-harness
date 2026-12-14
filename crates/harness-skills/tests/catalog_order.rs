// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The catalog section is part of the system text, so it must not move
//! when a skill is used: past the skills the preset names and the pinned
//! ones, its lines go by name.

use harness_core::Millis;
use harness_skills::catalog::{build, load, Selection};
use harness_skills::store::contract::document;
use harness_skills::{Root, SkillAt, StoredSkill};

fn stored(root: Root, name: &str, last_used: Option<Millis>) -> StoredSkill {
    StoredSkill {
        at: SkillAt {
            root,
            folder: name.to_owned(),
        },
        document: document(name, "A skill"),
        hash: String::new(),
        pinned: false,
        last_used,
    }
}

fn text(used: [Option<Millis>; 5]) -> (Option<String>, Vec<String>) {
    let names = [
        (Root::Personal, "alpha"),
        (Root::Bundled, "tidy"),
        (Root::App, "notes"),
        (Root::Bundled, "brief"),
        (Root::Personal, "zeta"),
    ];
    let all: Vec<StoredSkill> = names
        .iter()
        .zip(used)
        .map(|((root, name), at)| stored(*root, name, at))
        .collect();
    let (skills, refused) = load(&all);
    assert!(refused.is_empty(), "{refused:?}");
    let sources: Vec<String> = ["bundled", "app", "personal"].map(String::from).to_vec();
    let c = build(
        skills,
        &Selection {
            sources: &sources,
            kits: &[],
            entries: 64,
            bytes: 8192,
        },
    );
    (c.text, c.listed)
}

// T-RUN-07-2
#[test]
fn catalog_text_ignores_last_use() {
    let (first, listed) = text([None, Some(5), None, Some(1), Some(9)]);
    let (second, again) = text([Some(90), None, Some(70), Some(80), None]);
    assert!(first.is_some());
    assert_eq!(first, second);
    assert_eq!(listed, again);
    assert_eq!(listed, ["alpha", "brief", "notes", "tidy", "zeta"]);
}
