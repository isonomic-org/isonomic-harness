// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! One approval over several calls, through the host: an app that draws
//! batch approvals says so at creation; the batch is pending once, one
//! user-action token decides it, and every call it covers runs.

use harness_core::components::Components;
use harness_core::*;
use harness_host::*;

fn post() -> ToolSpec {
    ToolSpec {
        name: "post".into(),
        description: "Post a message.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![Effect::ActsOutward],
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

fn session(m: &MemoryHost, c: &Caller, batch: bool) -> SessionId {
    let opts = CreateOptions {
        components: Some(Components {
            batch,
            ..Components::default()
        }),
        ..CreateOptions::default()
    };
    let s = m
        .block_on(m.host.create_session(c, &PresetId::from("test"), opts))
        .unwrap();
    m.block_on(m.host.register_client_tools(c, &s, vec![post()]))
        .unwrap();
    s
}

fn send(m: &MemoryHost, c: &Caller, s: &SessionId, said: &str) {
    let input = Input {
        content: vec![Block::text(said)],
        client_ref: None,
        ..Input::default()
    };
    m.block_on(m.host.send(c, s, input)).unwrap();
}

fn invoked(m: &MemoryHost) -> Vec<CallId> {
    let got = m.clients.invoked.lock().unwrap();
    got.iter().map(|(_, _, c)| c.call.clone()).collect()
}

#[test]
fn one_token_decides_a_batch_and_every_call_it_covers_runs() {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = session(&m, &chat, true);
    m.model
        .calls(&[("post", r#"{"text":"a"}"#), ("post", r#"{"text":"b"}"#)]);
    send(&m, &chat, &s, "Post both.");
    let pending = m.block_on(m.host.list_approvals(&chat)).unwrap();
    assert_eq!(pending.len(), 1, "one approval for both calls");
    let req = pending[0].request.clone();
    assert_eq!(req.calls.len(), 2);
    let t = m.user_action(&chat, &s, &req.approval);
    m.block_on(m.host.decide_approval(
        &chat,
        &s,
        &req.approval,
        DecisionInput::Allow,
        None,
        Some(t),
    ))
    .unwrap();
    assert_eq!(invoked(&m), req.calls[..1].to_vec(), "the first runs");
    m.model.text("Posted both.");
    let ok = |n: &str| ClientOutcome::Ok(vec![Block::text(n)]);
    m.block_on(
        m.host
            .client_tool_result(&chat, &s, &req.calls[0], ok("Posted a."), None),
    )
    .unwrap();
    assert_eq!(invoked(&m), req.calls, "the second runs without asking");
    m.block_on(
        m.host
            .client_tool_result(&chat, &s, &req.calls[1], ok("Posted b."), None),
    )
    .unwrap();
    m.host.tick();
    let log = m.log(&s);
    let count = |t: &str| log.iter().filter(|e| e.event.type_name() == t).count();
    assert_eq!(count("approval.request"), 1);
    assert_eq!(count("approval.decision"), 1);
    assert_eq!(count("tool.result"), 2);
    assert!(m.block_on(m.host.list_approvals(&chat)).unwrap().is_empty());
}

#[test]
fn an_app_that_does_not_draw_batches_gets_one_approval_a_call() {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = session(&m, &chat, false);
    m.model.calls(&[("post", "{}"), ("post", "{}")]);
    send(&m, &chat, &s, "Post both.");
    let pending = m.block_on(m.host.list_approvals(&chat)).unwrap();
    assert_eq!(pending.len(), 1);
    assert!(pending[0].request.calls.is_empty());
    let start = m.log(&s).into_iter().find_map(|e| match e.event {
        Event::SessionStart(st) => Some(st),
        _ => None,
    });
    let line = serde_json::to_string(&start.unwrap().components).unwrap();
    assert!(!line.contains("batch"), "false is not written: {line}");
}
