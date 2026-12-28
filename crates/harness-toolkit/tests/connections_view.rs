// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the connection tools show: a search that needs every word, a
//! listing paged between operation lines, and an input that must be JSON
//! before the service is called.

use harness_core::contract::wait;
use harness_core::*;
use harness_toolkit::connectors::{list_text, Listed, ScriptedConnections};
use harness_toolkit::services::{Connection, Operation};
use harness_toolkit::ConnectorsKit;
use harness_tools::{Kit, ToolCtx, ToolOutput};

fn op(name: &str, description: &str) -> Operation {
    Operation {
        name: name.into(),
        description: description.into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        reads_only: false,
    }
}

fn listed(handle: &str, ops: Vec<Operation>) -> Listed {
    let names: Vec<&str> = ops.iter().map(|o| o.name.as_str()).collect();
    Listed {
        connection: Connection::new(handle, "Calendar", &names),
        operations: ops,
    }
}

// T-KIT-21-1
#[test]
fn find_needs_every_word() {
    let ops = vec![
        op("create_event", "Create a calendar event"),
        op("list_events", "List calendar events"),
        op("send_mail", "Send a message"),
    ];
    let text = list_text(&[listed("cal-1", ops)], "calendar create", 4096, 1).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("cal-1.")).collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].starts_with("cal-1.create_event (act): Create a calendar event"));
}

// T-KIT-21-2: paged with the listing's own closing line.
#[test]
fn listing_pages_at_operation_boundaries() {
    let fixed = "cal-1.op_00 (act): ; fields: none".len();
    let words = "w".repeat(160 - fixed);
    let ops: Vec<Operation> = (0..30).map(|i| op(&format!("op_{i:02}"), &words)).collect();
    let all = [listed("cal-1", ops)];
    let one = list_text(&all, "", 2048, 1).unwrap();
    assert!(one.len() <= 2048, "{}", one.len());
    let lines: Vec<&str> = one.lines().filter(|l| l.starts_with("cal-1.")).collect();
    assert_eq!(lines.len(), 12);
    assert!(lines.iter().all(|l| l.len() == 160));
    assert!(one.ends_with("part 1 of 3; give part 2 for more"), "{one}");
    assert_eq!(list_text(&all, "", 2048, 4), Err(3));
}

// T-KIT-21-3: the input check of the connection tools.
#[test]
fn input_is_json_text() {
    let svc = ScriptedConnections::new();
    let to = Value::object([("to", Value::object([("type", Value::from("string"))]))]);
    let schema = Value::object([
        ("type", Value::from("object")),
        ("properties", to),
        ("required", Value::from(vec!["to"])),
    ]);
    let send = Operation {
        input_schema: schema,
        ..op("send_mail", "Send a message")
    };
    svc.add(
        "chat",
        Connection::new("mail", "Mail", &["send_mail"]),
        vec![send],
    );
    let kit = ConnectorsKit::new(svc.clone());
    let s = SessionId::from("ses_1");
    let tools = kit.tools(&AppId::from("chat"), &s, &SessionClass::Interactive);
    let act = tools
        .iter()
        .find(|t| t.spec().name == "connection_act")
        .unwrap();
    let cx = ToolCtx {
        result_cap: None,
        turn: Some(TurnId::new("trn_0001")),
        asker: None,
        approved: true,
        session: s,
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 1_794_756_600_000,
        child: None,
    };
    // JSON that is not an object, and text that stops before its end.
    let kits = harness_core::kits::tool_errors::INPUT;
    let cases = [("[1, 2]", kits), ("{not json", "tool.cut")];
    for (text, want) in cases {
        let input = Value::object([
            ("connection", Value::from("mail")),
            ("operation", Value::from("send_mail")),
            ("input", Value::from(text)),
        ]);
        let ToolOutput::Done(d) = wait(act.call(&input, &cx)) else {
            panic!("a result")
        };
        assert_eq!(d.error.map(|e| e.code).as_deref(), Some(want), "{text}");
    }
    assert!(svc.calls().is_empty());
}
