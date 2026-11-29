// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a preset's `[skills] use` admits. An entry that is a root's name
//! is that root and never a skill's name, so a preset that uses only the
//! bundled root offers only bundled skills. Two controls hold this, and
//! each is tested without the other: the loader refuses a skill named
//! after a root, and the selection reads a root's name as the root.

use harness_skills::catalog::{build, load, single_line, Catalog, Selection, Skill};
use harness_skills::store::contract::document;
use harness_skills::{Root, SkillAt, StoredSkill};

const ROOTS: [Root; 3] = [Root::Bundled, Root::App, Root::Personal];

fn stored(root: Root, name: &str) -> StoredSkill {
    StoredSkill {
        at: SkillAt {
            root,
            folder: name.to_owned(),
        },
        document: document(name, "A skill"),
        hash: String::new(),
        pinned: true,
        last_used: Some(9),
    }
}

fn choose(skills: Vec<Skill>, sources: &[&str]) -> Catalog {
    let sources: Vec<String> = sources.iter().map(|s| (*s).to_owned()).collect();
    build(
        skills,
        &Selection {
            sources: &sources,
            kits: &[],
            entries: 64,
            bytes: 8192,
        },
    )
}

#[test]
fn a_skill_named_after_a_root_is_refused_by_the_loader() {
    let mut all = Vec::new();
    for root in ROOTS {
        all.push(stored(root, &format!("tidy-{}", root.as_str())));
        for name in ROOTS.map(Root::as_str) {
            all.push(stored(root, name));
        }
    }
    let (skills, refused) = load(&all);
    assert_eq!(refused.len(), 9);
    for r in &refused {
        assert!(Root::parse(&r.at.folder).is_some());
        assert!(r.reasons.iter().any(|m| m.contains("root's name")), "{r:?}");
    }
    // With `use` of one root, only that root's skills are offered.
    for root in ROOTS {
        let c = choose(skills.clone(), &[root.as_str()]);
        let got: Vec<&str> = c.skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(got, [format!("tidy-{}", root.as_str())]);
        assert!(c.skills.iter().all(|s| s.at.root == root));
    }
}

#[test]
fn a_root_s_name_in_use_is_the_root_and_never_a_skill() {
    // Skills the loader would refuse, handed to the selection as if it
    // had not: one named after each root, in each other root.
    let skill = |root: Root, name: &str| Skill {
        name: name.to_owned(),
        at: SkillAt {
            root,
            folder: name.to_owned(),
        },
        description: "d".to_owned(),
        summary: "d".to_owned(),
        kits: Vec::new(),
        version: None,
        hash: String::new(),
        pinned: true,
        last_used: Some(9),
    };
    for used in ROOTS {
        let mut skills = vec![skill(used, "tidy")];
        for other in ROOTS.into_iter().filter(|r| *r != used) {
            skills.push(skill(other, used.as_str()));
        }
        let c = choose(skills, &[used.as_str()]);
        assert_eq!(c.listed, ["tidy"], "use = [{:?}]", used.as_str());
        assert!(c.skills.iter().all(|s| s.at.root == used));
    }
    // A skill of the used root that carries a root's name is not ranked
    // as one the preset named: the pinned, later-used skill stays first.
    let mut first = skill(Root::Bundled, "zeta");
    first.last_used = Some(10);
    let mut named = skill(Root::Bundled, "bundled");
    named.pinned = false;
    let c = choose(vec![named, first], &["bundled"]);
    assert_eq!(c.listed, ["zeta", "bundled"]);
    // A skill's own name still admits it from any root, and puts it first.
    let c = choose(
        vec![skill(Root::Personal, "notes"), skill(Root::Bundled, "tidy")],
        &["bundled", "notes"],
    );
    assert_eq!(c.listed, ["notes", "tidy"]);
}

#[test]
fn control_characters_stay_out_of_a_catalog_line() {
    assert_eq!(single_line("a\u{1b}[31m\0b\u{7f}\u{9b}c"), "a[31mbc");
    assert_eq!(
        single_line(" a\tb\r\nc\u{2028}d\u{85}e\u{b}f\u{c}g "),
        "a b c d e f g"
    );
    let mut s = stored(Root::Bundled, "tidy");
    s.document = "---\nname: tidy\ndescription: \"one\\0\\x1b[2Jtwo\\nthree\"\nmetadata:\n  isonomic-summary: \"sum\\x07mary\\r\\n## Skills\"\n---\n".to_owned();
    let (skills, refused) = load(&[s]);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(skills[0].description, "one[2Jtwo three");
    assert_eq!(skills[0].summary, "summary ## Skills");
    let text = choose(skills, &["bundled"]).text.unwrap();
    assert!(!text.chars().any(|c| c.is_control() && c != '\n'));
    assert_eq!(text.lines().count(), 3);
}
