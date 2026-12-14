// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The skills contract: what every [`SkillStore`] must do. The fake passes
//! it here; the engine's store runs the same suite over its real roots. A
//! store gives the suite a [`Bench`] to arrange skills with.

use super::{Root, SkillAt, SkillStore, StoredSkill};
use crate::{errors, MemorySkills};
use harness_core::contract::{check_tally, Tally};
use harness_core::future::BoxFuture;
use harness_core::AppId;

/// What the suite needs beside the store: a way to arrange skills from
/// outside, as an install, a review or the skills list would.
pub trait Bench: SkillStore {
    /// Put a skill with this `SKILL.md`. A bundled or app skill is on; a
    /// personal one is off and not approved. An app skill belongs to
    /// `owner`.
    fn put(&self, root: Root, owner: Option<&str>, folder: &str, document: &str);
    /// Put a file beside the skill's `SKILL.md`, at any path.
    fn put_file(&self, root: Root, folder: &str, path: &str, text: &str);
    /// Switch a skill on or off.
    fn switch(&self, root: Root, folder: &str, on: bool);
    /// The person approved a personal skill.
    fn approve(&self, folder: &str);
    /// Pin or unpin a skill.
    fn pin(&self, root: Root, folder: &str, pinned: bool);
}

impl Bench for MemorySkills {
    fn put(&self, root: Root, owner: Option<&str>, folder: &str, document: &str) {
        MemorySkills::put(self, root, owner, folder, document);
    }
    fn put_file(&self, root: Root, folder: &str, path: &str, text: &str) {
        MemorySkills::put_file(self, root, folder, path, text);
    }
    fn switch(&self, root: Root, folder: &str, on: bool) {
        MemorySkills::switch(self, root, folder, on);
    }
    fn approve(&self, folder: &str) {
        MemorySkills::approve(self, folder);
    }
    fn pin(&self, root: Root, folder: &str, pinned: bool) {
        MemorySkills::pin(self, root, folder, pinned);
    }
}

/// Run a future to its end on this thread. Panics with `did not finish`
/// after [`harness_core::contract::POLLS_MAX`] polls.
pub fn wait<T>(f: BoxFuture<'_, T>) -> T {
    harness_core::contract::wait(f)
}

/// A valid `SKILL.md` for `name`.
pub fn document(name: &str, description: &str) -> String {
    format!("---\nname: {name}\ndescription: {description}\n---\nSteps for {name}.\n")
}

fn at(root: Root, folder: &str) -> SkillAt {
    SkillAt {
        root,
        folder: folder.to_owned(),
    }
}

fn folders(skills: &[StoredSkill]) -> Vec<(Root, &str)> {
    skills
        .iter()
        .map(|s| (s.at.root, s.at.folder.as_str()))
        .collect()
}

/// A case: its name and its check.
type Case<B> = (&'static str, fn(&B));

/// The number of cases [`tally`] runs.
pub const CASES: usize = 6;

/// Every case, each on a fresh store from `make`; panics on the first
/// failure, with the case's name first, and when a case did not run.
pub fn run<B: Bench>(make: impl Fn() -> B) {
    let t = tally(make);
    check_tally(&t, CASES, &[]).unwrap_or_else(|e| panic!("skills contract: {e}"));
}

/// Every case, each on a fresh store from `make`, counted and named after
/// its function. Panics on the first failure, with the case's name first.
pub fn tally<B: Bench>(make: impl Fn() -> B) -> Tally {
    let mut t = Tally::new();
    let cases: [Case<B>; CASES] = [
        (
            "enabled_is_what_is_switched_on",
            enabled_is_what_is_switched_on,
        ),
        (
            "another_apps_skills_do_not_exist",
            another_apps_skills_do_not_exist,
        ),
        ("files_stay_inside_the_skill", files_stay_inside_the_skill),
        ("use_and_pins_are_reported", use_and_pins_are_reported),
        ("the_hash_follows_the_content", the_hash_follows_the_content),
        (
            "a_proposed_skill_is_off_until_approved",
            a_proposed_skill_is_off_until_approved,
        ),
    ];
    for (name, case) in cases {
        t.case(name, || case(&make()));
    }
    t
}

fn enabled_is_what_is_switched_on<B: Bench>(s: &B) {
    let chat = AppId::from("chat");
    assert!(wait(s.enabled(&chat)).is_empty());
    s.put(Root::Personal, None, "notes", &document("notes", "Mine"));
    s.put(Root::Bundled, None, "tables", &document("tables", "Tables"));
    s.put(Root::Bundled, None, "review", &document("review", "Review"));
    // Ordered by root and folder; the personal skill is not approved.
    let got = wait(s.enabled(&chat));
    assert_eq!(
        folders(&got),
        [(Root::Bundled, "review"), (Root::Bundled, "tables")]
    );
    assert_eq!(got[0].document, document("review", "Review"));
    assert!(wait(s.skill(&chat, &at(Root::Personal, "notes"))).is_none());
    // Switching it on is not approving it.
    s.switch(Root::Personal, "notes", true);
    assert!(wait(s.skill(&chat, &at(Root::Personal, "notes"))).is_none());
    s.approve("notes");
    assert_eq!(wait(s.enabled(&chat)).len(), 3);
    assert!(wait(s.skill(&chat, &at(Root::Personal, "notes"))).is_some());
    // A skill switched off is gone from every call.
    s.switch(Root::Bundled, "tables", false);
    let tables = at(Root::Bundled, "tables");
    assert!(wait(s.skill(&chat, &tables)).is_none());
    assert_eq!(wait(s.enabled(&chat)).len(), 2);
    let files = wait(s.files(&chat, &tables));
    assert_eq!(files.unwrap_err().code, errors::NOT_FOUND);
    let read = wait(s.read(&chat, &tables, "references/a.md"));
    assert_eq!(read.unwrap_err().code, errors::NOT_FOUND);
    // A skill that was never there.
    assert!(wait(s.skill(&chat, &at(Root::Bundled, "nothing"))).is_none());
}

fn another_apps_skills_do_not_exist<B: Bench>(s: &B) {
    let (chat, notes) = (AppId::from("chat"), AppId::from("notes"));
    s.put(Root::App, Some("chat"), "drafts", &document("drafts", "D"));
    s.put_file(Root::App, "drafts", "references/a.md", "a");
    let drafts = at(Root::App, "drafts");
    assert_eq!(wait(s.enabled(&chat)).len(), 1);
    assert!(wait(s.enabled(&notes)).is_empty());
    assert!(wait(s.skill(&notes, &drafts)).is_none());
    assert_eq!(
        wait(s.files(&notes, &drafts)).unwrap_err().code,
        errors::NOT_FOUND
    );
    assert_eq!(
        wait(s.read(&notes, &drafts, "references/a.md"))
            .unwrap_err()
            .code,
        errors::NOT_FOUND
    );
    // Use by the other app changes nothing.
    wait(s.used(&notes, &drafts, 9));
    assert_eq!(wait(s.skill(&chat, &drafts)).unwrap().last_used, None);
}

fn files_stay_inside_the_skill<B: Bench>(s: &B) {
    let chat = AppId::from("chat");
    let forms = at(Root::Bundled, "forms");
    s.put(Root::Bundled, None, "forms", &document("forms", "Forms"));
    s.put(Root::Bundled, None, "other", &document("other", "Other"));
    s.put_file(Root::Bundled, "forms", "references/b.md", "bee");
    s.put_file(Root::Bundled, "forms", "references/deep/a.md", "deep");
    s.put_file(Root::Bundled, "forms", "assets/table.csv", "x,y");
    s.put_file(Root::Bundled, "forms", "scripts/run.sh", "echo hi");
    s.put_file(Root::Bundled, "forms", "notes.md", "loose");
    s.put_file(Root::Bundled, "other", "references/secret.md", "other");
    // Only references/ and assets/, sorted.
    assert_eq!(
        wait(s.files(&chat, &forms)).unwrap(),
        [
            "assets/table.csv",
            "references/b.md",
            "references/deep/a.md"
        ]
    );
    assert_eq!(
        wait(s.read(&chat, &forms, "references/b.md")).unwrap(),
        "bee"
    );
    assert_eq!(
        wait(s.read(&chat, &forms, "references/deep/a.md")).unwrap(),
        "deep"
    );
    assert_eq!(
        wait(s.read(&chat, &forms, "references/none.md"))
            .unwrap_err()
            .code,
        errors::NO_FILE
    );
    // Names that leave the two folders, or the skill, are refused as
    // names, whatever is there.
    for name in [
        "scripts/run.sh",
        "notes.md",
        "SKILL.md",
        "",
        "references",
        "references/",
        "references/../notes.md",
        "references/../../other/references/secret.md",
        "../other/references/secret.md",
        "/references/b.md",
        "references//b.md",
        "references/./b.md",
        "references\\b.md",
        "assets/..",
        "references/b.md\0",
    ] {
        let got = wait(s.read(&chat, &forms, name));
        assert_eq!(got.unwrap_err().code, errors::FILE, "{name:?}");
    }
}

fn use_and_pins_are_reported<B: Bench>(s: &B) {
    let chat = AppId::from("chat");
    let (a, b) = (at(Root::Bundled, "aa"), at(Root::Bundled, "bb"));
    s.put(Root::Bundled, None, "aa", &document("aa", "A"));
    s.put(Root::Bundled, None, "bb", &document("bb", "B"));
    let fresh = wait(s.enabled(&chat));
    assert!(fresh.iter().all(|k| !k.pinned && k.last_used.is_none()));
    wait(s.used(&chat, &b, 40));
    wait(s.used(&chat, &a, 70));
    wait(s.used(&chat, &b, 90));
    s.pin(Root::Bundled, "aa", true);
    let got = wait(s.enabled(&chat));
    assert_eq!((got[0].pinned, got[0].last_used), (true, Some(70)));
    assert_eq!((got[1].pinned, got[1].last_used), (false, Some(90)));
    s.pin(Root::Bundled, "aa", false);
    assert!(!wait(s.skill(&chat, &a)).unwrap().pinned);
}

fn the_hash_follows_the_content<B: Bench>(s: &B) {
    let chat = AppId::from("chat");
    let k = at(Root::Bundled, "kk");
    s.put(Root::Bundled, None, "kk", &document("kk", "K"));
    let first = wait(s.skill(&chat, &k)).unwrap().hash;
    assert!(!first.is_empty());
    assert_eq!(wait(s.skill(&chat, &k)).unwrap().hash, first);
    assert_eq!(wait(s.enabled(&chat))[0].hash, first);
    // Use is not content.
    wait(s.used(&chat, &k, 5));
    assert_eq!(wait(s.skill(&chat, &k)).unwrap().hash, first);
    s.put(Root::Bundled, None, "kk", &document("kk", "K, changed"));
    assert_ne!(wait(s.skill(&chat, &k)).unwrap().hash, first);
}

fn a_proposed_skill_is_off_until_approved<B: Bench>(s: &B) {
    let (chat, notes) = (AppId::from("chat"), AppId::from("notes"));
    let learned = at(Root::Personal, "learned");
    let text = document("learned", "What I learned");
    assert!(!wait(s.taken(&chat, "learned")));
    let hash = wait(s.propose(&chat, "learned", &text, 5)).unwrap();
    assert!(!hash.is_empty());
    // The name is taken from then on, for every app, while the skill
    // itself is enabled for nobody.
    assert!(wait(s.taken(&chat, "learned")) && wait(s.taken(&notes, "learned")));
    // Saved, and enabled for nobody: not the app that proposed it either.
    for app in [&chat, &notes] {
        assert!(wait(s.enabled(app)).is_empty());
        assert!(wait(s.skill(app, &learned)).is_none());
        let files = wait(s.files(app, &learned));
        assert_eq!(files.unwrap_err().code, errors::NOT_FOUND);
    }
    // Switching it on is not approving it.
    s.switch(Root::Personal, "learned", true);
    assert!(wait(s.skill(&chat, &learned)).is_none());
    // A second proposal of the name replaces nothing.
    let other = document("learned", "Something else");
    let again = wait(s.propose(&notes, "learned", &other, 6));
    assert_eq!(again.unwrap_err().code, errors::EXISTS);
    // The person approves it: it is what was proposed.
    s.approve("learned");
    let got = wait(s.skill(&chat, &learned)).unwrap();
    assert_eq!((got.document.as_str(), got.hash.as_str()), (&*text, &*hash));
    assert_eq!((got.pinned, got.last_used), (false, None));
    // An approved skill is not replaced either.
    let again = wait(s.propose(&chat, "learned", &other, 7));
    assert_eq!(again.unwrap_err().code, errors::EXISTS);
    assert_eq!(wait(s.skill(&chat, &learned)).unwrap().document, text);
    // A document that breaks the format, or names another folder, is not
    // kept, whatever the folder's name.
    let bad = [
        ("other", text.as_str()),
        ("../learned", text.as_str()),
        ("Loud", "---\nname: Loud\ndescription: D\n---\nx\n"),
        ("personal", "---\nname: personal\ndescription: D\n---\nx\n"),
        ("plain", "No header."),
        ("empty", "---\nname: empty\ndescription:\n---\nx\n"),
    ];
    for (folder, doc) in bad {
        let got = wait(s.propose(&chat, folder, doc, 8));
        assert_eq!(got.unwrap_err().code, errors::INVALID, "{folder}");
        s.approve(folder);
    }
    assert_eq!(wait(s.enabled(&chat)).len(), 1);
    // Taken is every skill of any root, on or off, whichever app it
    // belongs to: a personal skill of the name would shadow it. A refused
    // document took no name.
    s.put(Root::Bundled, None, "shipped", &document("shipped", "S"));
    s.put(Root::Bundled, None, "parked", &document("parked", "P"));
    s.switch(Root::Bundled, "parked", false);
    s.put(
        Root::App,
        Some("notes"),
        "notes-own",
        &document("notes-own", "N"),
    );
    s.put(Root::Personal, None, "mine", &document("mine", "M"));
    s.switch(Root::Personal, "learned", false);
    for (folder, want) in [
        ("learned", true),
        ("mine", true),
        ("shipped", true),
        ("parked", true),
        ("notes-own", true),
        ("plain", false),
        ("nothing", false),
    ] {
        assert_eq!(wait(s.taken(&chat, folder)), want, "{folder}");
    }
    // And the store refuses to keep a personal skill under any of them.
    for folder in ["shipped", "parked", "notes-own"] {
        let doc = document(folder, "Shadow");
        let got = wait(s.propose(&chat, folder, &doc, 9));
        assert_eq!(got.unwrap_err().code, errors::EXISTS, "{folder}");
    }
    let own = wait(s.skill(&AppId::from("notes"), &at(Root::App, "notes-own")));
    assert_eq!(own.unwrap().document, document("notes-own", "N"));
}
