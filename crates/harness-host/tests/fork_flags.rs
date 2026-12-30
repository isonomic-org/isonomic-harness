// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a parent session read stays with its forks: a fork whose parent
//! read private data and content from outside asks under the three-flag
//! rule before its first outward action.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// One of the preset's allowed names, with these effects.
struct Named(&'static str, Vec<Effect>);

impl Tool for Named {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.0.into(),
            description: "A tool.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Engine,
            effects: self.1.clone(),
            concurrency: Concurrency::Serial,
            scope: None,
        }
    }

    fn call<'a>(&'a self, _input: &'a Value, _cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async { ToolOutput::Done(ToolDone::ok("Done.")) })
    }
}

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

#[test]
fn fork_inherits_flags() {
    let mut cfg = memory_config();
    cfg.tools = vec![
        Arc::new(Named("now", vec![Effect::ReadsPrivateData])),
        Arc::new(Named("todo", vec![Effect::IngestsUntrustedContent])),
        Arc::new(Named("plan", vec![Effect::ActsOutward])),
    ];
    let m = MemoryHost::with(cfg);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let create = || {
        let test = PresetId::from("test");
        let made = m.host.create_session(&a, &test, CreateOptions::default());
        m.block_on(made).unwrap()
    };
    // The rule the first outward call of `s` asks under.
    let asks = |s: &SessionId| {
        m.model.calls(&[("plan", "{}")]);
        m.block_on(m.host.send(&a, s, say("Send it."))).unwrap();
        m.run();
        let rule = m.log(s).into_iter().find_map(|e| match e.event {
            Event::ApprovalRequest(r) => Some(r.rule),
            _ => None,
        });
        rule.expect("an outward action asks")
    };
    let parent = create();
    m.model.calls(&[("now", "{}"), ("todo", "{}")]);
    m.model.text("Read.");
    m.model.text("Reading");
    m.block_on(m.host.send(&a, &parent, say("Read both.")))
        .unwrap();
    m.run();
    let log = m.log(&parent);
    let turn = log.iter().find_map(|e| e.turn.clone()).unwrap();
    let fork = |from: &SessionId, turn: TurnId| {
        let at = ForkPoint::AfterTurn(turn);
        let made = m.host.fork_session(&a, from, at, ForkReason::Branch);
        m.block_on(made).unwrap()
    };
    let child = fork(&parent, turn);
    assert_eq!(asks(&child), ApprovalRule::ThreeFlag);
    // A session that read neither asks for another reason.
    assert_ne!(asks(&create()), ApprovalRule::ThreeFlag);
}
