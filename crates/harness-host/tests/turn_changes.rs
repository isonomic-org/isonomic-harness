// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The changed files of a turn (AGT-20): one entry per path with line
//! counts from the calls' meta, and the commands the turn ran.

mod common_agents;

use common_agents::*;
use harness_core::*;
use harness_host::{changes_of, AppKind, ChangeKind, HostError, TurnChange};

fn turn_of(b: &Bench, s: &SessionId) -> TurnId {
    let log = b.m.log(s);
    log.iter()
        .rev()
        .find_map(|e| e.turn.clone())
        .expect("a turn")
}

// T-AGT-20-1
#[test]
fn changes_to_one_path_merge_into_one_entry() {
    let b = bench(&[], "");
    let s = b.create();
    let write = r#"{"path":"Design/b.txt","text":"a\nb\n"}"#;
    let edit = r#"{"path":"Design/b.txt","find":"b\n","replace":"b\nc\n"}"#;
    b.m.model.calls(&[("write_file", write)]);
    b.m.model.calls(&[("edit_file", edit)]);
    b.m.model.text("Written.");
    b.send(&s, "Write b.txt, then add a line.");
    let turn = turn_of(&b, &s);
    let got =
        b.m.block_on(b.m.host.turn_changes(&b.app, &s, &turn))
            .unwrap();
    let calls: Vec<CallId> = b.results(&s).into_iter().map(|r| r.call).collect();
    assert_eq!(b.fs.get("f1", "b.txt").as_deref(), Some("a\nb\nc\n"));
    let want = TurnChange {
        path: "Design/b.txt".into(),
        kind: ChangeKind::Created,
        added: 3,
        removed: 0,
        call: calls[1].clone(),
    };
    assert_eq!(got.changes, vec![want]);
    assert_eq!((got.more, got.commands), (0, 0));
}

fn at(s: &SessionId, turn: &TurnId, event: Event) -> SessionEvent {
    SessionEvent {
        session: s.clone(),
        seq: 0,
        at: 0,
        turn: Some(turn.clone()),
        step: None,
        event,
    }
}

fn call(id: &str, tool: &str) -> Event {
    Event::ToolCall(ToolCall {
        call: CallId::from(id),
        tool: tool.into(),
        kind: ToolKind::Engine,
        input: Value::Null,
        input_raw: None,
        effects: Vec::new(),
        batch: None,
        child: None,
    })
}

fn done(id: &str, meta: Option<Value>) -> Event {
    Event::ToolResult(ToolResult {
        meta,
        call: CallId::from(id),
        outcome: ToolOutcome::Ok,
        content: vec![Block::text("Done.")],
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
    })
}

// T-AGT-20-2
#[test]
fn turn_changes_counts_commands_separately() {
    let (s, turn) = (SessionId::from("ses_1"), TurnId::from("trn_1"));
    let meta = Value::object([
        ("path", Value::from("Design/a.txt")),
        ("pre_image", Value::from("cal_1")),
        ("added", Value::from(1u64)),
        ("removed", Value::from(1u64)),
    ]);
    let events = [
        call("cal_1", "edit_file"),
        done("cal_1", Some(meta)),
        call("cal_2", "run_command"),
        done("cal_2", None),
        call("cal_3", "run_command"),
        done("cal_3", None),
    ];
    let events: Vec<_> = events.into_iter().map(|e| at(&s, &turn, e)).collect();
    let got = changes_of(&events);
    assert_eq!(got.changes.len(), 1);
    let c = &got.changes[0];
    assert_eq!((c.kind, c.added, c.removed), (ChangeKind::Edited, 1, 1));
    assert_eq!(got.commands, 2);
}

// T-AGT-20-3
#[test]
fn another_app_cannot_read_turn_changes() {
    let b = bench(&[], "");
    let s = b.create();
    b.m.model
        .calls(&[("write_file", r#"{"path":"Design/b.txt","text":"a\n"}"#)]);
    b.m.model.text("Written.");
    b.send(&s, "Write b.txt.");
    let turn = turn_of(&b, &s);
    let other = b.m.caller(&b.m.app_token("other", AppKind::FirstParty));
    let got = b.m.block_on(b.m.host.turn_changes(&other, &s, &turn));
    assert_eq!(got, Err(HostError::Unauthorized));
}
