// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The skill tools over the fake store: who may load what, what a search
//! returns, and that every result of a load fits the result cap and the
//! parts join back to the text (invariant 9).

use harness_core::*;
use harness_skills::catalog::Selection;
use harness_skills::store::contract::{document, wait};
use harness_skills::{errors, MemorySkills, Root, SkillKit, SkillStore};
use harness_tools::{ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

struct Bench {
    store: Arc<MemorySkills>,
    kit: Arc<SkillKit>,
}

fn bench() -> Bench {
    let store = Arc::new(MemorySkills::new());
    let kit = SkillKit::new(store.clone() as Arc<dyn SkillStore>);
    Bench { store, kit }
}

impl Bench {
    /// Start `session` for `app` with everything bundled, in a budget.
    fn open(&self, session: &str, app: &str, entries: usize) {
        let sources = vec!["bundled".to_owned()];
        let selection = Selection {
            sources: &sources,
            kits: &[],
            entries,
            bytes: 4096,
        };
        let app = AppId::from(app);
        let catalog = wait(Box::pin(self.kit.catalog(&app, &selection)));
        self.kit
            .open(&SessionId::from(session), &app, &catalog, &[]);
    }

    fn call(
        &self,
        session: &str,
        app: &str,
        tool: &str,
        input: Value,
        cap: Option<usize>,
    ) -> ToolDone {
        let tools = self.kit.tools();
        let t = tools.iter().find(|t| t.spec().name == tool).unwrap();
        let cx = ToolCtx {
            session: SessionId::from(session),
            app: AppId::from(app),
            call: CallId::from("cal_0001"),
            now: 77,
            child: None,
            result_cap: cap,
            turn: None,
            asker: None,
            approved: false,
        };
        match wait(t.call(&input, &cx)) {
            ToolOutput::Done(d) => d,
            ToolOutput::Ask(_) => panic!("skill tools never ask"),
        }
    }

    fn view(&self, session: &str, name: &str) -> ToolDone {
        let input = Value::object([("name", Value::from(name))]);
        self.call(session, "chat", "skill_view", input, None)
    }

    fn search(&self, query: &str) -> String {
        let input = Value::object([("query", Value::from(query))]);
        shown(&self.call("s1", "chat", "skill_search", input, None)).to_owned()
    }
}

fn shown(d: &ToolDone) -> &str {
    match &d.content[0] {
        Block::Text { text } => text,
        other => panic!("{other:?}"),
    }
}

fn code(d: &ToolDone) -> Option<&str> {
    d.error.as_ref().map(|e| e.code.as_str())
}

#[test]
fn the_tools_that_read_have_no_effect_no_scope_and_no_kit() {
    let tools = bench().kit.tools();
    assert_eq!(tools.len(), 3);
    for t in tools {
        let spec = t.spec();
        if spec.name == "skill_save" {
            continue;
        }
        assert!(spec.effects.is_empty() && spec.scope.is_none());
        assert!(t.kit().is_none());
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
        assert!(t.access(&Value::Null, &cx).is_none());
    }
}

#[test]
fn only_the_session_that_was_offered_a_skill_loads_it() {
    let b = bench();
    b.store
        .put(Root::Bundled, None, "tidy", &document("tidy", "Tidy"));
    // No session was opened.
    assert_eq!(code(&b.view("s1", "tidy")), Some(errors::UNAVAILABLE));
    b.open("s1", "chat", 8);
    assert_eq!(
        shown(&b.view("s1", "tidy")),
        "Skill tidy (bundled): part 1 of 1.\n\nSteps for tidy."
    );
    // Another session, and another app using this session's id.
    assert_eq!(code(&b.view("s2", "tidy")), Some(errors::UNAVAILABLE));
    let input = Value::object([("name", Value::from("tidy"))]);
    let other = b.call("s1", "notes", "skill_view", input, None);
    assert_eq!(code(&other), Some(errors::UNAVAILABLE));
    // A fork is offered what its parent is; a purge forgets both.
    b.kit.fork(&SessionId::from("s1"), &SessionId::from("s3"));
    assert!(b.view("s3", "tidy").error.is_none());
    b.kit.forget(&[SessionId::from("s1")]);
    assert_eq!(code(&b.view("s1", "tidy")), Some(errors::UNAVAILABLE));
    assert!(b.view("s3", "tidy").error.is_none());
    assert!(b.kit.offered(&SessionId::from("s1")).is_none());
}

#[test]
fn a_load_tells_the_store_and_a_skill_that_went_bad_is_refused() {
    let b = bench();
    b.store
        .put(Root::Bundled, None, "tidy", &document("tidy", "Tidy"));
    b.open("s1", "chat", 8);
    let done = b.view("s1", "tidy");
    let meta = done.meta.unwrap();
    assert_eq!(meta.get("skill"), Some(&Value::from("tidy")));
    assert_eq!(meta.get("root"), Some(&Value::from("bundled")));
    assert!(meta.get("version").is_none() && meta.get("file").is_none());
    let chat = AppId::from("chat");
    assert_eq!(wait(b.store.enabled(&chat))[0].last_used, Some(77));
    // The name is trimmed; an unknown name lists what there is.
    assert!(b.view("s1", "  tidy ").error.is_none());
    let missing = b.view("s1", "nothing");
    assert_eq!(code(&missing), Some(errors::NOT_FOUND));
    assert_eq!(
        shown(&missing),
        "No skill named nothing is offered. Skills: tidy."
    );
    // The skill is replaced by one that breaks the format.
    b.store
        .put(Root::Bundled, None, "tidy", "---\nname: Tidy\n---\n");
    let bad = b.view("s1", "tidy");
    assert_eq!(code(&bad), Some(errors::INVALID));
    assert!(bad.meta.is_none());
}

#[test]
fn a_search_returns_up_to_five_best_first() {
    let b = bench();
    let put = |name: &str, summary: &str| {
        b.store
            .put(Root::Bundled, None, name, &document(name, summary));
    };
    put("review-code", "Review a change for bugs.");
    put("fix-tests", "Find why a test fails.");
    put("write-tests", "Write tests for new code.");
    for i in 0..6 {
        put(&format!("notes-{i}"), "Keep notes.");
    }
    b.open("s1", "chat", 2);
    // A word in the name beats one in the summary; `test` finds `tests`.
    assert_eq!(
        b.search("test"),
        "Load one with skill_view.\n- fix-tests: Find why a test fails.\n- write-tests: Write tests for new code."
    );
    assert_eq!(
        b.search("review my code"),
        "Load one with skill_view.\n- review-code: Review a change for bugs."
    );
    // Never more than five.
    let many = b.search("notes");
    assert_eq!(
        many.lines().filter(|l| l.starts_with("- notes-")).count(),
        5
    );
    assert_eq!(b.search("zebra"), "No skill matches. Try other words.");
    let blank = Value::object([("query", Value::from("  "))]);
    let empty = b.call("s1", "chat", "skill_search", blank, None);
    assert_eq!(code(&empty), Some("tool.input"));
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn every_part_of_a_load_fits_the_cap_and_the_parts_cover_the_text() {
    let mut rng = Rng(0x1357_9bdf_2468_ace0);
    let pieces = ["A line of steps.\n", "é", "\u{1f4a1}", "word ", "\n\n", "x"];
    for round in 0..40 {
        let b = bench();
        // The longest name, and many files to list.
        let name = match round % 2 {
            0 => "t".repeat(64),
            _ => "tidy".to_owned(),
        };
        let body: String = (0..rng.below(1500))
            .map(|_| pieces[rng.below(pieces.len())])
            .collect();
        let doc = format!("---\nname: {name}\ndescription: d\n---\n{body}");
        b.store.put(Root::Bundled, None, &name, &doc);
        for i in 0..rng.below(30) {
            let path = format!("references/{}-{i}.md", "f".repeat(rng.below(60)));
            b.store.put_file(Root::Bundled, &name, &path, "x");
        }
        b.store
            .put_file(Root::Bundled, &name, "assets/long.txt", &body);
        b.open("s1", "chat", 8);
        for (given, cap) in [(None, 8192), (Some(1024), 1024), (Some(2048), 2048)] {
            // A session has one cap: each cap here starts with nothing
            // loaded, so no part is answered with the repeat stub.
            b.kit.compacted(&SessionId::from("s1"));
            for file in ["", "assets/long.txt"] {
                let want = if file.is_empty() {
                    body.trim()
                } else {
                    body.as_str()
                };
                let mut joined = String::new();
                let mut part = 1u64;
                loop {
                    let input = Value::object([
                        ("name", Value::from(name.as_str())),
                        ("file", Value::from(file)),
                        ("part", Value::from(part)),
                    ]);
                    let done = b.call("s1", "chat", "skill_view", input, given);
                    assert!(done.error.is_none(), "{:?}", done.error);
                    let text = shown(&done);
                    assert!(text.len() <= cap, "{} > {cap}", text.len());
                    let (head, rest) = text.split_once("\n\n").unwrap();
                    let total = match done.meta.as_ref().and_then(|m| m.get("parts")) {
                        Some(Value::Number(Number::Unsigned(n))) => *n,
                        other => panic!("{other:?}"),
                    };
                    assert!(head.contains(&format!("part {part} of {total}.")));
                    let chunk = match rest.rfind("\n\nFiles, shown with file: ") {
                        Some(i) if part == total && file.is_empty() => &rest[..i],
                        _ => rest,
                    };
                    joined.push_str(chunk);
                    if part == total {
                        break;
                    }
                    part += 1;
                }
                assert_eq!(joined, want);
            }
        }
    }
}

#[test]
fn a_result_with_a_personal_skills_text_names_the_personal_root() {
    let b = bench();
    b.store
        .put(Root::Bundled, None, "tidy", &document("tidy", "Tidy notes"));
    b.store
        .put(Root::Personal, None, "mine", &document("mine", "My notes"));
    b.store.approve("mine");
    let sources = vec!["bundled".to_owned(), "personal".to_owned()];
    let selection = Selection {
        sources: &sources,
        kits: &[],
        entries: 8,
        bytes: 4096,
    };
    let app = AppId::from("chat");
    let catalog = wait(Box::pin(b.kit.catalog(&app, &selection)));
    b.kit.open(&SessionId::from("s1"), &app, &catalog, &[]);
    let root = |d: &ToolDone| {
        let meta = d.meta.as_ref()?;
        meta.get("root").and_then(Value::as_str).map(str::to_owned)
    };
    // A loaded part names its root, whichever it is.
    assert_eq!(root(&b.view("s1", "mine")).as_deref(), Some("personal"));
    assert_eq!(root(&b.view("s1", "tidy")).as_deref(), Some("bundled"));
    // A refusal about the personal skill names it too; one about a
    // bundled skill, or about no skill at all, records nothing.
    let file = |name: &str| {
        let input = Value::object([
            ("name", Value::from(name)),
            ("file", Value::from("references/none.md")),
        ]);
        b.call("s1", "chat", "skill_view", input, None)
    };
    assert_eq!(code(&file("mine")), Some(errors::NO_FILE));
    assert_eq!(root(&file("mine")).as_deref(), Some("personal"));
    assert_eq!(code(&file("tidy")), Some(errors::NO_FILE));
    assert!(file("tidy").meta.is_none());
    // A refusal that only lists the offered names records nothing: a
    // name holds a to z, digits and hyphens, and no more.
    assert!(b.view("s1", "nothing").meta.is_none());
    // A search that returns the personal skill's summary says so.
    let search = |query: &str| {
        let input = Value::object([("query", Value::from(query))]);
        b.call("s1", "chat", "skill_search", input, None)
    };
    let found = search("notes");
    let meta = found.meta.expect("a personal skill was found");
    let roots = Value::from(vec!["bundled", "personal"]);
    assert_eq!(meta.get("roots"), Some(&roots));
    assert!(harness_core::skills::personal_text(
        "skill_search",
        Some(&meta)
    ));
    assert!(search("tidy").meta.is_none());
}
