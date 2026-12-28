// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The meters a helper's usage goes on, which no public call reads.

use crate::exec::lock;
use crate::scripted::{Lane, Reply};
use crate::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};

const PRESET: &str = "id = \"agents\"\nversion = 1\nname = \"Agents\"\nclass = \"interactive\"\n\
     [persona]\nprompt = \"You are a test assistant.\"\n\
     [model]\nid = \"test:scripted\"\nmax_output_tokens = 256\n\
     [kits]\nuse = [\"agents\"]\n\
     [limits]\ntokens = 200000\nsteps = 16\nwall_ms = 600000\n";

/// A reply that ends with `stop` and used `tokens` in all.
fn reply(event: ModelEvent, stop: ModelStop, tokens: u64) -> Reply {
    let usage = Usage {
        input_tokens: tokens - 100,
        output_tokens: 100,
        ..Usage::default()
    };
    Reply::Events(vec![Ok(event), Ok(ModelEvent::Done { stop, usage })])
}

fn call(tool: &str, input: &str, tokens: u64) -> Reply {
    let event = ModelEvent::ToolCall {
        tool: tool.into(),
        input: input.into(),
    };
    reply(event, ModelStop::ToolUse, tokens)
}

fn said(text: &str, tokens: u64) -> Reply {
    reply(ModelEvent::Text(text.into()), ModelStop::End, tokens)
}

// T-AGT-06-3
#[test]
fn child_usage_counts_against_the_parent_and_the_app() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&a, PRESET.into())).unwrap();
    m.model.lane(Lane {
        name: "child",
        pick: |r| r.system.starts_with("You are a helper"),
    });
    let task = r#"{"task":"Find the port","title":"Port"}"#;
    m.model.push(match call("delegate_task", task, 1000) {
        Reply::Events(e) => e,
        _ => unreachable!(),
    });
    m.model.push_on("child", call("now", "{}", 700));
    m.model.push_on("child", said("The port is 8443.", 300));
    m.model.push(vec![
        Ok(ModelEvent::Text("It is 8443.".into())),
        Ok(ModelEvent::Done {
            stop: ModelStop::End,
            usage: Usage::default(),
        }),
    ]);
    // Titled, so no title request uses tokens.
    let opts = CreateOptions {
        title: Some("Port".into()),
        ..CreateOptions::default()
    };
    let made = m.host.create_session(&a, &PresetId::from("agents"), opts);
    let s = m.block_on(made).unwrap();
    let input = Input {
        content: vec![Block::text("Where is the port?")],
        client_ref: None,
        user_action: None,
    };
    m.block_on(m.host.send(&a, &s, input)).unwrap();
    m.run();
    let log = m.log(&s);
    assert!(log.iter().any(|e| matches!(e.event, Event::TurnEnd(_))));
    let parent = m.host.0.slot(&s).expect("the parent");
    assert_eq!(lock(&parent.meter).tokens, 2000);
    let st = lock(&m.host.0.state);
    assert_eq!(st.app_meters[&AppId::from("chat")].tokens, 2000);
}
