// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls on the live channel, through the host: a show call's input
//! streams under the id it is then recorded with, and a running call's
//! output reaches subscribers before its result.

use harness_core::*;
use harness_host::*;
use harness_log::{ModelEvent, ModelStop};

fn host(preset: &str) -> (MemoryHost, Caller, SessionId) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let opts = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(&a, &PresetId::from(preset), opts))
        .unwrap();
    (m, a, s)
}

fn send(m: &MemoryHost, a: &Caller, s: &SessionId, said: &str) {
    let input = Input {
        content: vec![Block::text(said)],
        client_ref: None,
        ..Input::default()
    };
    m.block_on(m.host.send(a, s, input)).unwrap();
}

fn calls(m: &MemoryHost, s: &SessionId) -> Vec<ToolCall> {
    let log = m.log(s);
    log.into_iter()
        .filter_map(|e| match e.event {
            Event::ToolCall(c) => Some(c),
            _ => None,
        })
        .collect()
}

const TABLE: &str = r#"{"columns": [{"title": "City"}, {"title": "Rain", "numeric": true}], "rows": [["Lisbon", "774"], ["Porto", "1,254"]], "fallback_text": "Lisbon 774, Porto 1,254."}"#;

fn usage() -> Usage {
    Usage {
        input_tokens: 10,
        output_tokens: 5,
        ..Usage::default()
    }
}

#[test]
fn a_show_call_streams_under_the_id_it_is_recorded_with() {
    let (m, a, s) = host("chat");
    let mut sub = m.block_on(m.host.subscribe(&a, &s, 0)).unwrap();
    let (head, tail) = TABLE.split_at(30);
    let fragment = |text: &str| {
        Ok(ModelEvent::ToolInput {
            index: 0,
            tool: "show_table".into(),
            text: text.into(),
        })
    };
    m.model.push(vec![
        fragment(head),
        fragment(tail),
        Ok(ModelEvent::ToolCall {
            tool: "show_table".into(),
            input: TABLE.into(),
        }),
        Ok(ModelEvent::Done {
            stop: ModelStop::ToolUse,
            usage: usage(),
        }),
    ]);
    m.model.text("There it is.");
    m.model.text("A table");
    send(&m, &a, &s, "Show me.");
    m.host.tick();
    let deltas: Vec<LiveDelta> = sub
        .deltas()
        .into_iter()
        .filter(|d| d.kind == DeltaKind::ToolInput)
        .collect();
    assert_eq!(deltas.len(), 2, "{deltas:?}");
    let recorded = calls(&m, &s);
    assert_eq!(recorded.len(), 1);
    for d in &deltas {
        assert_eq!(d.call.as_ref(), Some(&recorded[0].call));
        assert_eq!(d.tool.as_deref(), Some("show_table"));
    }
    let text: String = deltas.iter().map(|d| d.text.as_str()).collect();
    assert_eq!(text, TABLE);
}

#[test]
fn a_running_client_call_streams_its_output_from_its_app_only() {
    let (m, a, s) = host("test");
    let run = ToolSpec {
        name: "run_report".into(),
        description: "Run the report.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    };
    m.block_on(m.host.register_client_tools(&a, &s, vec![run]))
        .unwrap();
    let mut sub = m.block_on(m.host.subscribe(&a, &s, 0)).unwrap();
    m.model.calls(&[("run_report", "{}")]);
    send(&m, &a, &s, "Run it.");
    let call = calls(&m, &s)[0].call.clone();
    m.block_on(m.host.tool_output(&a, &s, &call, "10%\n".into()))
        .unwrap();
    let out: Vec<LiveDelta> = sub
        .deltas()
        .into_iter()
        .filter(|d| d.kind == DeltaKind::ToolOutput)
        .collect();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].call.as_ref(), Some(&call));
    assert_eq!(out[0].text, "10%\n");
    // Another app gets nothing; the shell does not speak for an app's call.
    let docs = m.caller(&m.app_token("docs", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    let other = m.block_on(m.host.tool_output(&docs, &s, &call, "x".into()));
    assert_eq!(other, Err(HostError::NotFound));
    let by_shell = m.block_on(m.host.tool_output(&shell, &s, &call, "x".into()));
    assert_eq!(by_shell, Err(HostError::Unauthorized));
    // Once it ended, its output is refused.
    m.model.text("Done.");
    let ok = ClientOutcome::Ok(vec![Block::text("Report ready.")]);
    m.block_on(m.host.client_tool_result(&a, &s, &call, ok, None))
        .unwrap();
    let late = m.block_on(m.host.tool_output(&a, &s, &call, "late".into()));
    assert_eq!(late, Err(HostError::NotFound));
    let stored = m.log(&s);
    assert!(stored.iter().all(|e| !format!("{e:?}").contains("10%")));
}
