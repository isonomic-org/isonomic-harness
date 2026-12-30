// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The repeat stub (MEM-36): a part already shown at the same hash is
//! answered with one line, until a compaction; every check still runs.

use harness_core::*;
use harness_skills::catalog::Selection;
use harness_skills::loaded::{from_log, stub, Loaded};
use harness_skills::store::contract::wait;
use harness_skills::{errors, MemorySkills, Root, SkillKit, SkillStore};
use harness_tools::{ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

fn bench() -> (Arc<MemorySkills>, Arc<SkillKit>) {
    let store = Arc::new(MemorySkills::new());
    let body = format!("{}\n\n{}", "a".repeat(900), "b".repeat(900));
    let doc = format!("---\nname: fix-tests\ndescription: Fixes tests\n---\n{body}\n");
    store.put(Root::Bundled, None, "fix-tests", &doc);
    let kit = SkillKit::new(store.clone() as Arc<dyn SkillStore>);
    let sources = vec!["bundled".to_owned()];
    let selection = Selection {
        sources: &sources,
        kits: &[],
        entries: 8,
        bytes: 4096,
    };
    let app = AppId::from("chat");
    let catalog = wait(Box::pin(kit.catalog(&app, &selection)));
    kit.open(&SessionId::from("s1"), &app, &catalog, &[]);
    (store, kit)
}

fn view(kit: &Arc<SkillKit>) -> ToolDone {
    let tools = kit.tools();
    let t = tools
        .iter()
        .find(|t| t.spec().name == "skill_view")
        .unwrap();
    let cx = ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 77,
        child: None,
        result_cap: Some(1024),
        turn: None,
        asker: None,
        approved: false,
    };
    let input = Value::object([("name", Value::from("fix-tests"))]);
    match wait(t.call(&input, &cx)) {
        ToolOutput::Done(d) => d,
        ToolOutput::Ask(_) => panic!("never asks"),
    }
}

fn text(d: &ToolDone) -> &str {
    match &d.content[0] {
        Block::Text { text } => text,
        other => panic!("{other:?}"),
    }
}

// T-MEM-36-1
#[test]
fn second_identical_load_returns_stub() {
    let (_, kit) = bench();
    let first = view(&kit);
    assert!(text(&first).starts_with("Skill fix-tests (bundled): part 1 of 2."));
    let again = view(&kit);
    assert_eq!(
        text(&again),
        "Already loaded above (part 1 of 2). Nothing changed."
    );
    assert_eq!(text(&again), stub(1, 2));
    assert_eq!(first.meta, again.meta, "the usual meta");
    let meta = again.meta.as_ref().unwrap();
    assert_eq!(meta.get("skill").and_then(Value::as_str), Some("fix-tests"));
}

// T-MEM-36-2
#[test]
fn load_after_compaction_returns_full_text() {
    let (_, kit) = bench();
    view(&kit);
    kit.compacted(&SessionId::from("s1"));
    let got = view(&kit);
    assert!(text(&got).starts_with("Skill fix-tests (bundled): part 1 of 2."));
    assert!(text(&got).contains("aaaa"));
}

// T-MEM-36-3
#[test]
fn switched_off_skill_is_refused_at_the_call() {
    let (store, kit) = bench();
    view(&kit);
    store.switch(Root::Bundled, "fix-tests", false);
    let got = view(&kit);
    assert_eq!(
        got.error.as_ref().map(|e| e.code.as_str()),
        Some(errors::NOT_FOUND)
    );
    assert!(!text(&got).contains("Already loaded"));
}

#[test]
fn the_log_says_what_was_loaded_since_the_last_compaction() {
    let (_, kit) = bench();
    let done = view(&kit);
    let ev = |seq, event| SessionEvent {
        session: SessionId::from("s1"),
        seq,
        at: 0,
        turn: None,
        step: None,
        event,
    };
    let call = ToolCall {
        call: CallId::from("cal_0001"),
        tool: "skill_view".into(),
        kind: ToolKind::Engine,
        input: Value::object::<&str>([]),
        input_raw: None,
        effects: Vec::new(),
        batch: None,
        child: None,
    };
    let result = ToolResult {
        call: CallId::from("cal_0001"),
        outcome: ToolOutcome::Ok,
        content: Vec::new(),
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
        meta: done.meta.clone(),
    };
    let log = vec![
        ev(1, Event::ToolCall(call)),
        ev(2, Event::ToolResult(result)),
    ];
    let set = from_log(&log);
    let want = Loaded::from_meta(done.meta.as_ref().unwrap()).unwrap();
    assert!(set.contains(&want) && want.part == 1);
    // A fresh kit set from that log answers with the stub at once.
    let (_, other) = bench();
    other.loaded(&SessionId::from("s1"), &log);
    assert_eq!(text(&view(&other)), stub(1, 2));
}
