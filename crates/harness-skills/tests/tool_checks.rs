// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tools' own checks, against a store that makes none: it serves any
//! file it is asked for and lists files no skill may show. The harness's
//! half of each control must hold without the store's half.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_skills::catalog::Selection;
use harness_skills::store::contract::{document, wait};
use harness_skills::store::{StoreResult, MAX_FILE_BYTES};
use harness_skills::{errors, Root, SkillAt, SkillKit, SkillStore, StoredSkill};
use harness_tools::{ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

const SERVED: &str = "served by a store that checks nothing";

/// A store that serves whatever it is asked.
struct Open;

impl SkillStore for Open {
    fn enabled<'a>(&'a self, _: &'a AppId) -> BoxFuture<'a, Vec<StoredSkill>> {
        Box::pin(async {
            vec![StoredSkill {
                at: SkillAt {
                    root: Root::Bundled,
                    folder: "tidy".to_owned(),
                },
                document: document("tidy", "Tidy a folder"),
                hash: "h".to_owned(),
                pinned: false,
                last_used: None,
            }]
        })
    }

    fn skill<'a>(&'a self, app: &'a AppId, _: &'a SkillAt) -> BoxFuture<'a, Option<StoredSkill>> {
        Box::pin(async move { self.enabled(app).await.pop() })
    }

    fn files<'a>(
        &'a self,
        _: &'a AppId,
        _: &'a SkillAt,
    ) -> BoxFuture<'a, StoreResult<Vec<String>>> {
        Box::pin(async {
            Ok([
                "references/forms.md",
                "scripts/run.sh",
                "../../etc/passwd",
                "references/../SKILL.md",
                "/abs/secret",
            ]
            .map(str::to_owned)
            .to_vec())
        })
    }

    fn read<'a>(
        &'a self,
        _: &'a AppId,
        _: &'a SkillAt,
        _: &'a str,
    ) -> BoxFuture<'a, StoreResult<String>> {
        Box::pin(async { Ok(SERVED.to_owned()) })
    }

    fn used<'a>(&'a self, _: &'a AppId, _: &'a SkillAt, _: Millis) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn taken<'a>(&'a self, _: &'a AppId, _: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
    }

    fn propose<'a>(
        &'a self,
        _: &'a AppId,
        _: &'a str,
        _: &'a str,
        _: Millis,
    ) -> BoxFuture<'a, StoreResult<String>> {
        Box::pin(async { Ok("kept".to_owned()) })
    }
}

fn kit() -> Arc<SkillKit> {
    let kit = SkillKit::new(Arc::new(Open) as Arc<dyn SkillStore>);
    let sources = vec!["bundled".to_owned()];
    let selection = Selection {
        sources: &sources,
        kits: &[],
        entries: 8,
        bytes: 4096,
    };
    let app = AppId::from("chat");
    let catalog = wait(Box::pin(kit.catalog(&app, &selection)));
    assert_eq!(catalog.listed, ["tidy"]);
    kit.open(&SessionId::from("s1"), &app, &catalog, &[]);
    kit.open_with(&SessionId::from("s2"), &app, &catalog, &[], true);
    kit
}

fn save(kit: &Arc<SkillKit>, session: &str, name: &str, text: &str) -> (ToolDone, bool) {
    let tools = kit.tools();
    let t = tools
        .iter()
        .find(|t| t.spec().name == "skill_save")
        .unwrap();
    let cx = ToolCtx {
        session: SessionId::from(session),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 5,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
    };
    let input = Value::object([
        ("name", Value::from(name)),
        ("description", Value::from("What I learned")),
        ("text", Value::from(text)),
    ]);
    let resolved = wait(t.access(&input, &cx).expect("a save resolves")).is_ok();
    match wait(t.call(&input, &cx)) {
        ToolOutput::Done(d) => (d, resolved),
        ToolOutput::Ask(_) => panic!("skill tools never ask a question of their own"),
    }
}

#[test]
fn a_save_is_checked_by_the_tool_whatever_the_store_takes() {
    let kit = kit();
    let code = |d: &ToolDone| d.error.as_ref().map(|e| e.code.clone());
    // The store takes anything; the tool lets a valid, new skill through.
    let (done, resolved) = save(&kit, "s2", "learned", "Do the thing.");
    assert_eq!((done.outcome.clone(), resolved), (ToolOutcome::Ok, true));
    // A session that may not save, a taken name, a name that leaves the
    // root, a root's name, hidden text and text over the limit: refused
    // before the person is asked, and again as the call runs.
    let long = "x".repeat(harness_skills::save::MAX_TEXT_BYTES + 1);
    let rows = [
        ("s1", "learned", "Do the thing.", errors::UNAVAILABLE),
        ("s9", "learned", "Do the thing.", errors::UNAVAILABLE),
        ("s2", "tidy", "Do the thing.", errors::EXISTS),
        ("s2", "../tidy", "Do the thing.", errors::INVALID),
        ("s2", "personal", "Do the thing.", errors::INVALID),
        ("s2", "learned", "Do the\u{202e} thing.", errors::INVALID),
        ("s2", "learned", &long, errors::INVALID),
        ("s2", "learned", "  ", errors::INVALID),
    ];
    for (session, name, text, want) in rows {
        let (done, resolved) = save(&kit, session, name, text);
        assert_eq!(code(&done).as_deref(), Some(want), "{session} {name}");
        assert!(!resolved, "{session} {name}");
    }
}

fn view(kit: &Arc<SkillKit>, file: &str, cap: Option<usize>) -> ToolDone {
    let tools = kit.tools();
    let t = tools
        .iter()
        .find(|t| t.spec().name == "skill_view")
        .unwrap();
    let cx = ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 5,
        child: None,
        result_cap: cap,
        turn: None,
        asker: None,
        approved: false,
    };
    let input = Value::object([("name", Value::from("tidy")), ("file", Value::from(file))]);
    match wait(t.call(&input, &cx)) {
        ToolOutput::Done(d) => d,
        ToolOutput::Ask(_) => panic!("skill tools never ask"),
    }
}

fn shown(d: &ToolDone) -> &str {
    match &d.content[0] {
        Block::Text { text } => text,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_name_the_tool_does_not_allow_is_refused_whatever_the_store_serves() {
    let kit = kit();
    let long = format!("references/{}.md", "a".repeat(1_000_000));
    for file in [
        "../../etc/passwd",
        "references/../../etc/passwd",
        "references/../SKILL.md",
        "references/./forms.md",
        "references//forms.md",
        "references/",
        "references",
        "/etc/passwd",
        "/references/forms.md",
        "references\\..\\x",
        "references/a\0b",
        "references/a\nb",
        "references/%2e%2e/x",
        "references/\u{ff0e}\u{ff0e}/../x",
        "scripts/run.sh",
        "SKILL.md",
        "assets/../scripts/run.sh",
        "C:/references/x",
        "~/references/x",
        long.as_str(),
    ] {
        let done = view(&kit, file, None);
        let code = done.error.as_ref().map(|e| e.code.as_str());
        if file == "references/%2e%2e/x" {
            // Not a climbing path: the name is taken as written, and a
            // store reads it as a folder with that name.
            assert_eq!(code, None);
            continue;
        }
        assert_eq!(code, Some(errors::FILE), "{:.60}", file);
        assert!(!shown(&done).contains(SERVED), "{:.60}", file);
        assert!(done.meta.is_none(), "{:.60}", file);
    }
    // An allowed name is served, and the result records the name whole.
    let done = view(&kit, "references/forms.md", None);
    assert!(done.error.is_none() && shown(&done).contains(SERVED));
    let meta = done.meta.unwrap();
    assert_eq!(
        meta.get("file").and_then(Value::as_str),
        Some("references/forms.md")
    );
    // The longest name the tool takes bounds what a result records.
    let edge = format!("references/{}", "a".repeat(MAX_FILE_BYTES - 11));
    assert!(view(&kit, &edge, None).error.is_none());
    assert_eq!(
        view(&kit, &format!("{edge}a"), None).error.unwrap().code,
        errors::FILE
    );
}

#[test]
fn the_list_of_files_shows_only_what_the_tool_would_show() {
    let done = view(&kit(), "", None);
    assert!(done.error.is_none());
    let text = shown(&done);
    assert!(
        text.ends_with("Files, shown with file: references/forms.md"),
        "{text}"
    );
    for hidden in ["scripts", "passwd", "..", "/abs"] {
        assert!(!text.contains(hidden), "{hidden}: {text}");
    }
}

#[test]
fn a_result_cap_under_the_smallest_is_refused_inside_the_cap() {
    let kit = kit();
    for cap in [0, 1, 10, 100, 1023] {
        for file in ["", "references/forms.md"] {
            let done = view(&kit, file, Some(cap));
            let e = done.error.as_ref().expect("refused");
            assert_eq!(e.code, errors::UNAVAILABLE);
            assert!(e.message.len() <= cap, "{} > {cap}", e.message.len());
            assert!(shown(&done).len() <= cap.max(e.message.len()));
        }
    }
    assert!(view(&kit, "", Some(1024)).error.is_none());
}
