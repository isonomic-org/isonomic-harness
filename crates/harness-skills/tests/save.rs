// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `skill_save` over the fake store (`docs/skills.md`): what a call must
//! hold, what the person is shown, what is stored, and that a saved skill
//! is offered to nobody until the person approves it.

use harness_core::access::Access;
use harness_core::*;
use harness_skills::catalog::Selection;
use harness_skills::save::{Draft, MAX_TEXT_BYTES};
use harness_skills::store::contract::{document, wait};
use harness_skills::{errors, header, MemorySkills, Root, SkillAt, SkillKit, SkillStore};
use harness_tools::{ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

struct Bench {
    store: Arc<MemorySkills>,
    kit: Arc<SkillKit>,
}

fn selection(sources: &[String]) -> Selection<'_> {
    Selection {
        sources,
        kits: &[],
        entries: 8,
        bytes: 4096,
    }
}

/// A store with one bundled skill, and a session `s1` of `chat` that is
/// offered everything and may save.
fn bench() -> Bench {
    let store = Arc::new(MemorySkills::new());
    store.put(Root::Bundled, None, "tidy", &document("tidy", "Tidy"));
    let kit = SkillKit::new(store.clone() as Arc<dyn SkillStore>);
    let b = Bench { store, kit };
    b.open("s1", true);
    b
}

fn input(name: &str, description: &str, text: &str) -> Value {
    Value::object([
        ("name", Value::from(name)),
        ("description", Value::from(description)),
        ("text", Value::from(text)),
    ])
}

fn code(d: &ToolDone) -> Option<&str> {
    d.error.as_ref().map(|e| e.code.as_str())
}

fn shown(d: &ToolDone) -> &str {
    match &d.content[0] {
        Block::Text { text } => text,
        other => panic!("{other:?}"),
    }
}

impl Bench {
    /// Start `session` for `chat` with every root offered.
    fn open(&self, session: &str, save: bool) -> Vec<String> {
        let sources = ["bundled", "app", "personal"].map(str::to_owned).to_vec();
        let app = AppId::from("chat");
        let catalog = wait(Box::pin(self.kit.catalog(&app, &selection(&sources))));
        let id = SessionId::from(session);
        self.kit.open_with(&id, &app, &catalog, &[], save);
        catalog.skills.into_iter().map(|s| s.name).collect()
    }

    fn cx(session: &str, cap: Option<usize>) -> ToolCtx {
        ToolCtx {
            session: SessionId::from(session),
            app: AppId::from("chat"),
            call: CallId::from("cal_0001"),
            now: 77,
            child: None,
            result_cap: cap,
            turn: None,
            asker: None,
            approved: false,
        }
    }

    fn access(&self, session: &str, input: &Value) -> Result<Access, Box<ToolDone>> {
        let tools = self.kit.tools();
        let t = tools.iter().find(|t| t.spec().name == "skill_save");
        let cx = Self::cx(session, None);
        wait(t.unwrap().access(input, &cx).expect("a save resolves")).map_err(Box::new)
    }

    fn call(&self, session: &str, tool: &str, input: &Value) -> ToolDone {
        let tools = self.kit.tools();
        let t = tools.iter().find(|t| t.spec().name == tool).unwrap();
        match wait(t.call(input, &Self::cx(session, None))) {
            ToolOutput::Done(d) => d,
            ToolOutput::Ask(_) => panic!("skill tools ask no question of their own"),
        }
    }

    fn enabled(&self) -> Vec<String> {
        let all = wait(self.store.enabled(&AppId::from("chat")));
        all.into_iter().map(|s| s.at.folder).collect()
    }
}

const TEXT: &str = "# Fix a failing test\n\n1. Run it alone.\n2. Read the first error.\n";

#[test]
fn the_access_is_the_persons_skills_whole_and_for_once_only() {
    let b = bench();
    let long = format!("{TEXT}{}", "More steps.\n".repeat(900));
    assert!(long.len() > 8 * 1024 && long.len() <= MAX_TEXT_BYTES);
    let got = b
        .access("s1", &input("fix-tests", "Find why a test fails.", &long))
        .unwrap();
    assert_eq!(got.scope.kind, ScopeKind::Skills);
    assert_eq!(
        (got.scope.id.as_str(), got.scope.label.as_str()),
        ("personal", "Your skills")
    );
    // Never undone by the engine, never confined, never for longer.
    assert!(!got.reversible && !got.confined);
    assert_eq!(got.remember, Remember::Once);
    assert_eq!(got.effects, None);
    // Every value whole, whatever the result cap is.
    let preview: Vec<(&str, &str)> = got
        .preview
        .iter()
        .map(|p| (p.label.as_str(), p.value.as_str()))
        .collect();
    assert_eq!(
        preview,
        [
            ("Name", "fix-tests"),
            ("Description", "Find why a test fails."),
            ("Instructions", long.trim()),
        ]
    );
    // Resolving stores nothing.
    assert_eq!(b.enabled(), ["tidy"]);
    b.store.approve("fix-tests");
    assert_eq!(b.enabled(), ["tidy"]);
}

#[test]
fn a_save_is_proposed_off_and_listed_nowhere_until_the_person_approves_it() {
    let b = bench();
    let call = input("fix-tests", "Find why a test fails.", TEXT);
    let done = b.call("s1", "skill_save", &call);
    assert_eq!(done.outcome, ToolOutcome::Ok);
    assert!(
        shown(&done).starts_with("Proposed. fix-tests is saved as a personal skill that is off.")
    );
    let meta = done.meta.clone().unwrap();
    assert_eq!(meta.get("skill").and_then(Value::as_str), Some("fix-tests"));
    assert_eq!(meta.get("state").and_then(Value::as_str), Some("proposed"));
    // The result brings no skill's text in: it is not personal text.
    assert!(!harness_core::skills::personal_text(
        "skill_save",
        done.meta.as_ref()
    ));
    // Not enabled, not in a new session's catalog, not loadable, not found.
    assert_eq!(b.enabled(), ["tidy"]);
    assert_eq!(b.open("s2", true), ["tidy"]);
    for session in ["s1", "s2"] {
        let view = b.call(session, "skill_view", &input("fix-tests", "", ""));
        assert_eq!(code(&view), Some(errors::NOT_FOUND));
        let query = Value::object([("query", Value::from("failing test"))]);
        let found = b.call(session, "skill_search", &query);
        assert!(!shown(&found).contains("fix-tests"));
    }
    // The same name again replaces nothing, before or after approval,
    // and is refused before anyone is asked.
    let again = input("fix-tests", "Something else.", "Other text.");
    for session in ["s1", "s2"] {
        let refused = b.access(session, &again).unwrap_err();
        assert_eq!(code(&refused), Some(errors::EXISTS));
        assert_eq!(
            code(&b.call(session, "skill_save", &again)),
            Some(errors::EXISTS)
        );
    }
    // The person approves it in their list: it is what was shown.
    b.store.approve("fix-tests");
    let at = SkillAt {
        root: Root::Personal,
        folder: "fix-tests".to_owned(),
    };
    let stored = wait(b.store.skill(&AppId::from("chat"), &at)).unwrap();
    assert_eq!(
        meta.get("hash").and_then(Value::as_str),
        Some(stored.hash.as_str())
    );
    let doc = header::read(&stored.document).unwrap();
    assert!(doc.header.problems(Some("fix-tests")).is_empty());
    assert_eq!(
        doc.header.description.as_deref(),
        Some("Find why a test fails.")
    );
    assert_eq!(doc.body, TEXT.trim());
    // A saved skill claims nothing: no kits, no tools, no version.
    assert!(doc.header.metadata.is_empty() && doc.header.allowed_tools.is_none());
    // The sessions that were running are offered what they were; a new
    // one sees it, and a save over it is refused before anyone is asked.
    assert_eq!(
        code(&b.call("s1", "skill_view", &input("fix-tests", "", ""))),
        Some(errors::NOT_FOUND)
    );
    assert_eq!(b.open("s3", true), ["fix-tests", "tidy"]);
    let refused = b.access("s3", &again).unwrap_err();
    assert_eq!(code(&refused), Some(errors::EXISTS));
}

#[test]
fn a_session_that_may_not_save_is_refused_before_anyone_is_asked() {
    let b = bench();
    b.open("s2", false);
    let call = input("fix-tests", "Find why a test fails.", TEXT);
    // Not allowed by its preset; never opened; another app's session.
    for session in ["s2", "s9"] {
        assert_eq!(
            code(&b.access(session, &call).unwrap_err()),
            Some(errors::UNAVAILABLE)
        );
        assert_eq!(
            code(&b.call(session, "skill_save", &call)),
            Some(errors::UNAVAILABLE)
        );
    }
    let tools = b.kit.tools();
    let t = tools
        .iter()
        .find(|t| t.spec().name == "skill_save")
        .unwrap();
    let other = ToolCtx {
        app: AppId::from("notes"),
        ..Bench::cx("s1", None)
    };
    let got = wait(t.access(&call, &other).unwrap());
    assert_eq!(code(&got.unwrap_err()), Some(errors::UNAVAILABLE));
    b.store.approve("fix-tests");
    assert_eq!(b.enabled(), ["tidy"]);
    // A fork may save where its parent may, and not where it may not.
    b.kit.fork(&SessionId::from("s1"), &SessionId::from("f1"));
    b.kit.fork(&SessionId::from("s2"), &SessionId::from("f2"));
    assert!(b.access("f1", &call).is_ok());
    assert!(b.access("f2", &call).is_err());
}

#[test]
fn a_name_a_description_or_a_text_that_breaks_the_rules_is_refused() {
    let b = bench();
    let d = "Find why a test fails.";
    let long = "x".repeat(MAX_TEXT_BYTES + 1);
    let wide = "d".repeat(1025);
    let rows: &[(&str, &str, &str, &str)] = &[
        // The format's name rule, and the names a preset reads as roots.
        ("", d, TEXT, errors::INVALID),
        ("Fix-Tests", d, TEXT, errors::INVALID),
        ("fix_tests", d, TEXT, errors::INVALID),
        ("-fix", d, TEXT, errors::INVALID),
        ("fix--tests", d, TEXT, errors::INVALID),
        ("fix/tests", d, TEXT, errors::INVALID),
        ("../fix", d, TEXT, errors::INVALID),
        ("f\u{456}x", d, TEXT, errors::INVALID),
        ("bundled", d, TEXT, errors::INVALID),
        ("app", d, TEXT, errors::INVALID),
        ("personal", d, TEXT, errors::INVALID),
        // An enabled skill's name, from any root: a save shadows nothing.
        ("tidy", d, TEXT, errors::EXISTS),
        // The description: 1 to 1024 characters, nothing hidden.
        ("fix-tests", "", TEXT, errors::INVALID),
        ("fix-tests", " \n ", TEXT, errors::INVALID),
        ("fix-tests", &wide, TEXT, errors::INVALID),
        ("fix-tests", "Find\u{200b} it.", TEXT, errors::INVALID),
        ("fix-tests", "Find\u{1b}[8m it.", TEXT, errors::INVALID),
        // The text: not empty, within the limit, nothing hidden.
        ("fix-tests", d, "", errors::INVALID),
        ("fix-tests", d, " \n\t", errors::INVALID),
        ("fix-tests", d, &long, errors::INVALID),
        ("fix-tests", d, "Step.\u{0}", errors::INVALID),
        ("fix-tests", d, "Step \u{202e}txet", errors::INVALID),
        ("fix-tests", d, "Step.\u{e0041}", errors::INVALID),
    ];
    for (name, description, text, want) in rows {
        let call = input(name, description, text);
        let asked = b.access("s1", &call);
        assert_eq!(
            code(&asked.unwrap_err()),
            Some(*want),
            "{name:?} {description:?}"
        );
        let done = b.call("s1", "skill_save", &call);
        assert_eq!(code(&done), Some(*want), "{name:?} {description:?}");
        assert!(shown(&done).len() < 400);
    }
    // A field of the wrong kind, or missing, reads as empty.
    let odd = Value::object([("name", Value::from(7u64)), ("text", Value::from(TEXT))]);
    assert_eq!(
        code(&b.call("s1", "skill_save", &odd)),
        Some(errors::INVALID)
    );
    assert_eq!(b.enabled(), ["tidy"]);
    // The limits themselves are allowed.
    let edge = input(
        &"a".repeat(64),
        &"d".repeat(1024),
        &"x".repeat(MAX_TEXT_BYTES),
    );
    assert_eq!(b.call("s1", "skill_save", &edge).outcome, ToolOutcome::Ok);
}

#[test]
fn a_name_another_apps_skill_has_is_refused_before_anyone_is_asked() {
    let b = bench();
    // Another app's own skill, and a bundled one that is off: this
    // session is offered neither, but a personal skill of either name
    // would replace it once approved.
    let theirs = document("house-style", "Notes' reviewed style");
    b.store
        .put(Root::App, Some("notes"), "house-style", &theirs);
    b.store
        .put(Root::Bundled, None, "parked", &document("parked", "P"));
    b.store.switch(Root::Bundled, "parked", false);
    assert_eq!(b.open("s2", true), ["tidy"]);
    for name in ["house-style", "parked"] {
        let call = input(name, "Write the way the notes app does.", TEXT);
        let refused = b.access("s2", &call).unwrap_err();
        assert_eq!(code(&refused), Some(errors::EXISTS), "{name}");
        assert_eq!(
            shown(&refused),
            format!("A skill named {name} already exists. Choose another name.")
        );
        let done = b.call("s2", "skill_save", &call);
        assert_eq!(code(&done), Some(errors::EXISTS), "{name}");
    }
    // The other app still has its own skill, and nothing personal was kept.
    let notes = wait(b.store.enabled(&AppId::from("notes")));
    let notes: Vec<_> = notes
        .iter()
        .map(|s| (s.at.root, s.document.as_str()))
        .collect();
    assert!(notes.contains(&(Root::App, theirs.as_str())));
    assert!(!notes.iter().any(|(root, _)| *root == Root::Personal));
}

#[test]
fn a_personal_skill_that_is_off_holds_its_name_before_anyone_is_asked() {
    let b = bench();
    // Written by the person and never approved; approved, then switched
    // off. Neither is enabled, so no session is offered it.
    b.store
        .put(Root::Personal, None, "drafted", &document("drafted", "D"));
    b.store
        .put(Root::Personal, None, "retired", &document("retired", "R"));
    b.store.approve("retired");
    b.store.switch(Root::Personal, "retired", false);
    assert_eq!(b.open("s2", true), ["tidy"]);
    for name in ["drafted", "retired"] {
        let call = input(name, "Find why a test fails.", TEXT);
        let refused = b.access("s2", &call).unwrap_err();
        assert_eq!(code(&refused), Some(errors::EXISTS), "{name}");
        assert_eq!(
            shown(&refused),
            format!("A skill named {name} already exists. Choose another name.")
        );
        assert_eq!(
            code(&b.call("s2", "skill_save", &call)),
            Some(errors::EXISTS)
        );
    }
    // What the person kept is untouched.
    b.store.approve("drafted");
    let at = SkillAt {
        root: Root::Personal,
        folder: "drafted".to_owned(),
    };
    let kept = wait(b.store.skill(&AppId::from("chat"), &at)).unwrap();
    assert_eq!(kept.document, document("drafted", "D"));
}

#[test]
fn a_character_that_does_not_show_is_refused_wherever_it_is() {
    let b = bench();
    // One of each kind: controls, soft hyphen, joiners and fillers,
    // blanks, zero-width and direction marks, separators, variation
    // selectors, annotation marks, format controls and tags.
    let hidden = [
        '\u{0}',
        '\u{8}',
        '\u{b}',
        '\u{c}',
        '\u{d}',
        '\u{1b}',
        '\u{7f}',
        '\u{85}',
        '\u{9b}',
        '\u{ad}',
        '\u{34f}',
        '\u{61c}',
        '\u{115f}',
        '\u{1160}',
        '\u{17b4}',
        '\u{17b5}',
        '\u{180b}',
        '\u{180e}',
        '\u{180f}',
        '\u{200b}',
        '\u{200d}',
        '\u{200f}',
        '\u{2028}',
        '\u{2029}',
        '\u{202a}',
        '\u{202e}',
        '\u{2060}',
        '\u{2064}',
        '\u{2066}',
        '\u{2069}',
        '\u{206f}',
        '\u{2800}',
        '\u{3164}',
        '\u{fe00}',
        '\u{fe0e}',
        '\u{fe0f}',
        '\u{feff}',
        '\u{ffa0}',
        '\u{fff0}',
        '\u{fff9}',
        '\u{fffb}',
        '\u{1bca0}',
        '\u{1d173}',
        '\u{1d17a}',
        '\u{e0001}',
        '\u{e0041}',
        '\u{e007f}',
        '\u{e0100}',
        '\u{e01ef}',
        '\u{e0fff}',
    ];
    let d = "Find why a test fails.";
    for c in hidden {
        assert!(harness_skills::save::hidden(c), "{c:?}");
        // At the start, between words and at the end, of either field.
        for at in [
            format!("{c}Run it."),
            format!("Run{c} it."),
            format!("Run it.{c}"),
        ] {
            for call in [input("fix-tests", d, &at), input("fix-tests", &at, TEXT)] {
                let asked = b.access("s1", &call).unwrap_err();
                assert_eq!(code(&asked), Some(errors::INVALID), "{c:?}");
                assert!(shown(&asked).ends_with("holds characters that do not show."));
                let done = b.call("s1", "skill_save", &call);
                assert_eq!(code(&done), Some(errors::INVALID), "{c:?}");
            }
        }
    }
    b.store.approve("fix-tests");
    assert_eq!(b.enabled(), ["tidy"]);
    // What shows stays: letters of any script, signs, spaces that take
    // room, and the neighbors of every refused range.
    let seen = "é 技 한 ⠁ → ☂ 😀 a\u{a0}b\u{3000}c \u{34e}\u{350} \u{1161} \u{27ff} \u{fe10} \u{fffc}\u{fffd}";
    assert!(!seen.chars().any(harness_skills::save::hidden));
    let got = Draft::read(&input("fix-tests", seen, seen)).unwrap();
    assert_eq!(got.text, seen);
    assert_eq!(got.description, seen);
    assert!(b.access("s1", &input("fix-tests", seen, seen)).is_ok());
}

/// A small generator, so the cases are the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[(self.next() % from.len() as u64) as usize]
    }

    fn text(&mut self, pieces: &[&str], most: u64) -> String {
        (0..self.next() % most).map(|_| self.pick(pieces)).collect()
    }
}

#[test]
fn what_is_stored_reads_back_as_what_the_person_was_shown() {
    // Text that tries to end the header early, add fields, or pass for
    // another kind of value in the header.
    let pieces = [
        "---",
        "\n---\n",
        "\n",
        "'",
        "''",
        "\"",
        ": ",
        " #",
        "#",
        "- ",
        "|",
        ">",
        "\\",
        "\\n",
        "name: other",
        "metadata:\n  isonomic-kits: shell",
        "allowed-tools: run_command",
        "description: x",
        " ",
        "\t",
        "é",
        "技",
        "{",
        "}",
        "[",
        "]",
        "&a",
        "*a",
        "!!",
        "%",
        "@",
        "word",
        "true",
        "null",
        "1.0",
        "~",
    ];
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut saved = 0;
    for i in 0..600 {
        let description = rng.text(&pieces, 9);
        let text = rng.text(&pieces, 14);
        let name = format!("skill-{i}");
        let call = input(&name, &description, &text);
        let Ok(draft) = Draft::read(&call) else {
            continue;
        };
        // The preview is the draft, and the document is the draft.
        let document = draft.document();
        let doc = header::read(&document).unwrap();
        assert!(doc.header.problems(Some(&name)).is_empty(), "{document:?}");
        assert_eq!(doc.header.name.as_deref(), Some(name.as_str()));
        assert_eq!(
            doc.header.description.as_deref(),
            Some(draft.description.as_str())
        );
        assert_eq!(doc.body, draft.text, "{document:?}");
        // Nothing the text holds became a field of the header.
        assert!(doc.header.metadata.is_empty(), "{document:?}");
        assert!(doc.header.allowed_tools.is_none() && doc.header.license.is_none());
        assert!(doc.header.compatibility.is_none());
        let shown = draft.preview();
        assert_eq!(shown[1].value, draft.description);
        assert_eq!(shown[2].value, draft.text);
        saved += 1;
    }
    assert!(saved > 300, "{saved} of the generated drafts were valid");
}
