// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The knowledge base tools over the fake, and the fake against the
//! contract.

use harness_core::*;
use harness_policy::{Flags, Policy, Verdict};
use harness_toolkit::files::contract::wait;
use harness_toolkit::kb::{codes, contract, kb_tools, KnowledgeBase, MemoryKb};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

fn cx(call: &str) -> ToolCtx {
    ToolCtx {
        result_cap: None,
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from(call),
        now: 1_794_756_600_000,
        child: None,
    }
}

fn kb() -> Arc<MemoryKb> {
    let kb = MemoryKb::default();
    kb.put(
        "chat",
        "doc_0001",
        "Launch plan",
        "# Launch plan\n\nShip the beta on Friday.\n\n- Write the notes\n- Tell the team\n",
    );
    kb.put(
        "chat",
        "doc_0002",
        "Budget",
        "Rent and food for the beta team.",
    );
    kb.put("other", "doc_0001", "Secret", "Not for chat.");
    Arc::new(kb)
}

fn tool(kb: &Arc<MemoryKb>, name: &str) -> Arc<dyn Tool> {
    kb_tools(Arc::clone(kb) as Arc<dyn KnowledgeBase>)
        .into_iter()
        .find(|t| t.spec().name == name)
        .expect("a kb tool")
}

fn run(kb: &Arc<MemoryKb>, name: &str, input: Value) -> ToolDone {
    match wait(tool(kb, name).call(&input, &cx("cal_0001"))) {
        ToolOutput::Done(d) => d,
        ToolOutput::Ask(q) => panic!("unexpected question {q:?}"),
    }
}

fn shown(d: &ToolDone) -> String {
    d.content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.clone(),
            Block::Json { value } => serde_json::to_string(value).unwrap_or_default(),
            other => format!("{other:?}"),
        })
        .collect()
}

fn code(d: &ToolDone) -> String {
    d.error.as_ref().map(|e| e.code.clone()).unwrap_or_default()
}

fn args(pairs: Vec<(&str, Value)>) -> Value {
    Value::object(pairs)
}

#[test]
fn the_fake_passes_the_contract() {
    contract::run(MemoryKb::default);
}

#[test]
fn three_tools_with_the_effects_policy_reads() {
    let kb = kb();
    let tools = kb_tools(kb.clone());
    let names: Vec<String> = tools.iter().map(|t| t.spec().name).collect();
    assert_eq!(names, ["kb_search", "kb_read", "kb_write"]);
    for t in &tools[..2] {
        let s = t.spec();
        assert_eq!(
            s.effects,
            [Effect::ReadsPrivateData, Effect::IngestsUntrustedContent]
        );
        assert_eq!(s.concurrency, Concurrency::Parallel);
        assert_eq!(s.kind, ToolKind::Engine);
        assert!(s.scope.is_none());
    }
    let w = tools[2].spec();
    assert_eq!(w.effects, [Effect::ModifiesData]);
    assert_eq!(w.concurrency, Concurrency::Serial);
    // A write is never made without the person: policy asks every time,
    // at every autonomy level, and lets the reads run.
    let policy = Policy::default();
    assert!(matches!(
        policy.evaluate(&w, &Flags::default()),
        Verdict::Ask(ApprovalRule::Grant)
    ));
    assert_eq!(
        policy.evaluate(&tools[1].spec(), &Flags::default()),
        Verdict::Allow
    );
}

#[test]
fn the_tools_are_offered_only_where_there_is_a_knowledge_base() {
    let kb = kb();
    for t in kb_tools(kb.clone()) {
        assert!(t.offered(&AppId::from("chat")));
        assert!(!t.offered(&AppId::from("com.isonomic.none")));
    }
}

#[test]
fn search_finds_the_owners_documents_with_their_versions() {
    let kb = kb();
    let d = run(&kb, "kb_search", args(vec![("query", "beta".into())]));
    assert_eq!(d.outcome, ToolOutcome::Ok);
    let text = shown(&d);
    assert!(
        text.contains("doc_0001") && text.contains("doc_0002"),
        "{text}"
    );
    assert!(text.contains("\"version\":1"), "{text}");
    assert!(!text.contains("Secret"), "{text}");
    let one = run(
        &kb,
        "kb_search",
        args(vec![("query", "beta".into()), ("limit", Value::from(1u64))]),
    );
    assert_eq!(shown(&one).matches("\"doc\"").count(), 1);
    let none = run(&kb, "kb_search", args(vec![("query", "zebra".into())]));
    assert_eq!(none.outcome, ToolOutcome::Ok);
    assert!(shown(&none).contains("No document matches"));
    for bad in [
        args(vec![]),
        args(vec![("query", "  ".into())]),
        args(vec![("query", "beta".into()), ("limit", Value::from(0u64))]),
        args(vec![("query", "beta".into()), ("limit", "two".into())]),
    ] {
        assert_eq!(code(&run(&kb, "kb_search", bad)), codes::INPUT);
    }
}

#[test]
fn read_gives_the_markdown_shadow_with_a_header() {
    let kb = kb();
    let d = run(&kb, "kb_read", args(vec![("doc", "doc_0001".into())]));
    let text = shown(&d);
    assert!(
        text.starts_with("[doc_0001 \"Launch plan\", version 1: lines 1-6 of 6]\n# Launch plan\n"),
        "{text}"
    );
    assert!(text.ends_with("- Tell the team\n"), "{text}");
    let page = run(
        &kb,
        "kb_read",
        args(vec![
            ("doc", "doc_0001".into()),
            ("from_line", Value::from(3u64)),
            ("lines", Value::from(1u64)),
        ]),
    );
    assert_eq!(
        shown(&page),
        "[doc_0001 \"Launch plan\", version 1: lines 3-3 of 6; go on with from_line 4]\n\
         Ship the beta on Friday.\n"
    );
    let past = args(vec![
        ("doc", "doc_0001".into()),
        ("from_line", Value::from(9u64)),
    ]);
    assert_eq!(code(&run(&kb, "kb_read", past)), codes::INPUT);
    let missing = run(&kb, "kb_read", args(vec![("doc", "doc_0009".into())]));
    assert_eq!(code(&missing), codes::NOT_FOUND);
    assert_eq!(code(&run(&kb, "kb_read", args(vec![]))), codes::INPUT);
}

#[test]
fn a_long_document_is_read_in_pages_that_cover_it() {
    let kb = MemoryKb::default();
    let body: String = (1..=3000)
        .map(|n| format!("Line {n} of the long doc.\n"))
        .collect();
    kb.put("chat", "long", "Long", &body);
    kb.put("chat", "wide", "Wide", &"é".repeat(20_000));
    let kb = Arc::new(kb);
    let mut seen = String::new();
    let mut from = 1u64;
    loop {
        let d = run(
            &kb,
            "kb_read",
            args(vec![
                ("doc", "long".into()),
                ("from_line", Value::from(from)),
            ]),
        );
        let text = shown(&d);
        assert!(text.len() <= harness_toolkit::kb::RESULT_CAP + 200);
        let (head, page) = text.split_once('\n').expect("a header");
        seen.push_str(page);
        match head.split_once("from_line ") {
            Some((_, next)) => from = next.trim_end_matches(']').parse().expect("a number"),
            None => break,
        }
    }
    assert_eq!(
        seen, body,
        "pages cover the document with no gap or overlap"
    );
    // One line over the cap is still shown, cut on a character boundary.
    let wide = shown(&run(&kb, "kb_read", args(vec![("doc", "wide".into())])));
    assert!(wide.ends_with("…\n") && wide.len() <= harness_toolkit::kb::RESULT_CAP + 200);
}

#[test]
fn write_creates_then_updates_over_the_version_read() {
    let kb = kb();
    let made = run(
        &kb,
        "kb_write",
        args(vec![
            ("title", "Retro".into()),
            ("markdown", "# Retro\n\nWhat went well.\n".into()),
        ]),
    );
    assert_eq!(made.outcome, ToolOutcome::Ok, "{}", shown(&made));
    let text = shown(&made);
    assert!(
        text.contains("\"created\":true") && text.contains("\"version\":1"),
        "{text}"
    );
    let meta = made.meta.expect("meta for the person's view");
    assert_eq!(meta.get("doc"), Some(&Value::from("doc_0003")));
    assert_eq!(kb.writes().len(), 1);
    assert_eq!(kb.writes()[0].1, CallId::from("cal_0001"));

    let update = |base: u64| {
        args(vec![
            ("doc", "doc_0003".into()),
            (
                "markdown",
                "# Retro\n\nWhat went well, and what did not.\n".into(),
            ),
            ("base_version", Value::from(base)),
        ])
    };
    let d = run(&kb, "kb_write", update(1));
    assert!(shown(&d).contains("\"version\":2"), "{}", shown(&d));
    let read = shown(&run(&kb, "kb_read", args(vec![("doc", "doc_0003".into())])));
    assert!(
        read.contains("version 2") && read.contains("what did not"),
        "{read}"
    );
    // Written over a version that is no longer current: refused, unchanged.
    let stale = run(&kb, "kb_write", update(1));
    assert_eq!(code(&stale), codes::CONFLICT);
    assert!(shown(&stale).contains("read it again"));
    assert_eq!(kb.writes().len(), 2);
}

#[test]
fn write_refuses_what_it_cannot_do() {
    let kb = kb();
    let md = || ("markdown", Value::from("text"));
    for (bad, want) in [
        (args(vec![("title", "T".into())]), codes::INPUT),
        (args(vec![md()]), codes::INPUT),
        (args(vec![md(), ("doc", "doc_0001".into())]), codes::INPUT),
        (
            args(vec![
                md(),
                ("title", "T".into()),
                ("base_version", Value::from(1u64)),
            ]),
            codes::INPUT,
        ),
        (
            args(vec![
                md(),
                ("doc", "doc_0009".into()),
                ("base_version", Value::from(1u64)),
            ]),
            codes::NOT_FOUND,
        ),
        (
            args(vec![
                md(),
                ("doc", "doc_0001".into()),
                ("base_version", Value::from(-1i64)),
            ]),
            codes::INPUT,
        ),
    ] {
        let d = run(&kb, "kb_write", bad.clone());
        assert_eq!(code(&d), want, "{bad:?}");
        assert_eq!(d.outcome, ToolOutcome::Error);
    }
    assert!(kb.writes().is_empty());
    let read = shown(&run(&kb, "kb_read", args(vec![("doc", "doc_0001".into())])));
    assert!(read.contains("version 1"), "{read}");
}
