// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Skills as built (MEM-34, MEM-35, MEM-37, MEM-38), pinned: the name
//! rule, the personal copy, the catalog's budget and closing line, the
//! search, and a draft with a hidden character.

use harness_core::*;
use harness_skills::catalog::{self, Catalog, Selection};
use harness_skills::save::Draft;
use harness_skills::store::contract::{document, wait};
use harness_skills::{errors, MemorySkills, Root, SkillKit, SkillStore};
use harness_tools::{ToolCtx, ToolOutput};
use std::sync::Arc;

fn catalog_of(store: &Arc<MemorySkills>, entries: usize, bytes: usize) -> (Arc<SkillKit>, Catalog) {
    let kit = SkillKit::new(store.clone() as Arc<dyn SkillStore>);
    let sources = vec!["bundled".to_owned(), "personal".to_owned()];
    let selection = Selection {
        sources: &sources,
        kits: &[],
        entries,
        bytes,
    };
    let cat = wait(Box::pin(kit.catalog(&AppId::from("chat"), &selection)));
    (kit, cat)
}

// T-MEM-34-1
#[test]
fn name_with_capital_letter_is_refused() {
    let store = Arc::new(MemorySkills::new());
    store.put(
        Root::Bundled,
        None,
        "Fix-Tests",
        &document("Fix-Tests", "Fixes tests"),
    );
    let all = wait(store.enabled(&AppId::from("chat")));
    let (skills, refused) = catalog::load(&all);
    assert!(skills.is_empty(), "not offered");
    assert_eq!(refused.len(), 1);
    assert!(!refused[0].reasons.is_empty());
}

// T-MEM-34-2
#[test]
fn personal_copy_wins_over_bundled() {
    let store = Arc::new(MemorySkills::new());
    store.put(
        Root::Bundled,
        None,
        "fix-tests",
        &document("fix-tests", "Fixes tests"),
    );
    store.put(
        Root::Personal,
        None,
        "fix-tests",
        &document("fix-tests", "Fixes tests"),
    );
    // A personal skill is on once the person approves it.
    store.approve("fix-tests");
    let (_, cat) = catalog_of(&store, 8, 600);
    let named: Vec<_> = cat
        .skills
        .iter()
        .filter(|s| s.name == "fix-tests")
        .collect();
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].at.root, Root::Personal);
}

// T-MEM-35-2
#[test]
fn closing_line_counts_skills_off_the_lines() {
    let store = Arc::new(MemorySkills::new());
    for i in 0..20 {
        let name = format!("skill-{i:02}");
        store.put(Root::Bundled, None, &name, &document(&name, "Does a thing"));
    }
    let (_, cat) = catalog_of(&store, 8, 600);
    let text = cat.text.expect("a section");
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("- ")).collect();
    assert_eq!(lines.len(), 9, "8 skills and the closing line");
    assert!(lines[8].contains("12 more"), "{}", lines[8]);
    assert!(text.len() <= 600);
}

// T-MEM-37-2
#[test]
fn search_is_not_offered_when_catalog_fits() {
    let store = Arc::new(MemorySkills::new());
    for i in 0..6 {
        let name = format!("skill-{i}");
        store.put(Root::Bundled, None, &name, &document(&name, "Does a thing"));
    }
    let (_, cat) = catalog_of(&store, 8, 600);
    assert_eq!(cat.tools(), ["skill_view"]);
}

// T-MEM-37-1
#[test]
fn search_returns_at_most_five_best_first() {
    let store = Arc::new(MemorySkills::new());
    store.put(
        Root::Bundled,
        None,
        "fix-tests",
        &document("fix-tests", "Repairs failing tests"),
    );
    for i in 0..6 {
        let name = format!("other-{i}");
        store.put(
            Root::Bundled,
            None,
            &name,
            &document(&name, "Writes tests for code"),
        );
    }
    let (kit, cat) = catalog_of(&store, 2, 600);
    kit.open(&SessionId::from("s1"), &AppId::from("chat"), &cat, &[]);
    let tools = kit.tools();
    let t = tools
        .iter()
        .find(|t| t.spec().name == "skill_search")
        .unwrap();
    let cx = ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 0,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
    };
    let input = Value::object([("query", Value::from("tests"))]);
    let ToolOutput::Done(d) = wait(t.call(&input, &cx)) else {
        panic!("never asks")
    };
    let Block::Text { text } = &d.content[0] else {
        panic!("text")
    };
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("- ")).collect();
    assert_eq!(lines.len(), 5, "{text}");
    assert!(lines[0].starts_with("- fix-tests: "), "{text}");
}

// T-MEM-38-1
#[test]
fn hidden_character_in_text_is_refused() {
    let input = Value::object([
        ("name", Value::from("fix-tests")),
        ("description", Value::from("Fixes tests")),
        ("text", Value::from("Run the tests\u{200b}")),
    ]);
    match Draft::read(&input) {
        Err((code, _)) => assert_eq!(code, errors::INVALID),
        Ok(_) => panic!("a hidden character is refused"),
    }
}
