// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The skills-basic fixture is what the skill tools return. The catalog is
//! built again over the fixture's seed with the Intel profile's budget and
//! must be the recorded system prompt's last section; every recorded call
//! is run again, in order, and its content, meta and error code must match
//! the recorded result. The save is resolved again: the approval the
//! fixture records must be what the tool resolves, and the denied call
//! stores nothing.

use harness_core::offer::offer;
use harness_core::*;
use harness_skills::catalog::Selection;
use harness_skills::store::contract::wait;
use harness_skills::{MemorySkills, Root, SkillKit, SkillStore};
use harness_testkit::fixtures::{skills_basic, skills_basic as seed};
use harness_tools::{ToolCtx, ToolOutput};
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn the_fixture_is_what_the_catalog_and_the_tools_return() {
    let store = Arc::new(MemorySkills::new());
    for s in seed::seed() {
        let root = Root::parse(s.root).unwrap();
        store.put(root, None, s.folder, &s.document);
        for (path, text) in s.files {
            store.put_file(root, s.folder, path, text);
        }
        if root == Root::Personal {
            store.approve(s.folder);
        }
        store.pin(root, s.folder, s.pinned);
    }
    let kit = SkillKit::new(store.clone());
    let app = AppId::from("chat");
    let fixture = skills_basic();
    let session = fixture.events[0].session.clone();

    // The catalog, inside the Intel profile's budget.
    let table = offer(Some(&Profile::Intel), "local:small", true);
    let sources: Vec<String> = seed::SOURCES.iter().map(|s| (*s).to_owned()).collect();
    let selection = Selection {
        sources: &sources,
        kits: &[],
        entries: table.skill_entries,
        bytes: table.skill_bytes,
    };
    let catalog = wait(Box::pin(kit.catalog(&app, &selection)));
    assert_eq!(catalog.text.as_deref(), Some(seed::CATALOG));
    assert!(seed::CATALOG.len() <= table.skill_bytes);
    assert_eq!(table.result_cap, Some(seed::CAP));
    let system = fixture.events.iter().find_map(|e| match &e.event {
        Event::System(s) if s.origin == SystemOrigin::Preset => Some(s.text.clone()),
        _ => None,
    });
    assert_eq!(
        system.unwrap(),
        format!("{}\n\n{}", seed::PROMPT, seed::CATALOG)
    );
    let tools = fixture.events.iter().find_map(|e| match &e.event {
        Event::StepStart(s) => s.tools.clone(),
        _ => None,
    });
    let mut names: Vec<String> = tools.unwrap().into_iter().map(|t| t.name).collect();
    names.sort();
    // The preset allows saving, so the save comes with the catalog's two.
    let mut brings = catalog.tools();
    brings.push("skill_save");
    brings.sort();
    assert_eq!(names, brings);
    kit.open_with(&session, &app, &catalog, &[], true);
    let before = wait(store.enabled(&app)).len();

    let tools = kit.tools();
    let mut open: HashMap<CallId, ToolCall> = HashMap::new();
    let (mut checked, mut asked) = (0, 0);
    for e in fixture.events {
        let cx = |call: &CallId| ToolCtx {
            session: e.session.clone(),
            app: app.clone(),
            call: call.clone(),
            now: 0,
            child: None,
            result_cap: Some(seed::CAP),
            turn: None,
            asker: None,
            approved: false,
        };
        match e.event {
            Event::ToolCall(c) => {
                let reads = c.tool != "skill_save";
                assert_eq!(c.effects.is_empty(), reads, "only a save has an effect");
                open.insert(c.call.clone(), c);
            }
            Event::ApprovalRequest(a) => {
                // Only the save asks, and the request is its access.
                let c = &open[a.call.as_ref().expect("an approval for a call")];
                assert_eq!(c.tool, "skill_save");
                let t = tools.iter().find(|t| t.spec().name == c.tool).unwrap();
                let cx = cx(&c.call);
                let access = wait(t.access(&c.input, &cx).expect("a save resolves")).unwrap();
                assert_eq!(a.scope, Some(access.scope));
                assert_eq!(a.preview, access.preview);
                assert_eq!(a.preview[2].value, seed::SAVE.2, "the whole text");
                assert_eq!(a.reversible, Some(false));
                assert_eq!(access.remember, Remember::Once);
                assert_eq!(a.remember, Some(Remember::Once));
                assert_eq!(
                    (a.rule, a.effects),
                    (ApprovalRule::Grant, c.effects.clone())
                );
                asked += 1;
            }
            Event::ApprovalDecision(d) => {
                assert_eq!((d.decision, d.remember), (Decision::Deny, None));
            }
            Event::ToolResult(r) if r.outcome == ToolOutcome::Denied => {
                // The denied save never ran.
                let c = open.remove(&r.call).expect("a result follows its call");
                assert_eq!(c.tool, "skill_save");
            }
            Event::ToolResult(r) => {
                let c = open.remove(&r.call).expect("a result follows its call");
                let t = tools.iter().find(|t| t.spec().name == c.tool).unwrap();
                let cx = cx(&c.call);
                let ToolOutput::Done(done) = wait(t.call(&c.input, &cx)) else {
                    panic!("skill tools never ask");
                };
                assert_eq!(done.content, r.content, "{}", r.call.as_str());
                assert_eq!(done.meta, r.meta, "{}", r.call.as_str());
                let code = |e: Option<ErrorInfo>| e.map(|e| e.code);
                assert_eq!(code(done.error), code(r.error), "{}", r.call.as_str());
                for b in &r.content {
                    assert!(matches!(b, Block::Text { text } if text.len() <= seed::CAP));
                }
                checked += 1;
            }
            _ => {}
        }
    }
    assert_eq!((checked, asked), (7, 1));
    // Nothing was saved: the store holds what it held, and approving the
    // proposed name finds nothing to approve.
    store.approve(seed::SAVE.0);
    assert_eq!(wait(store.enabled(&app)).len(), before);
}
