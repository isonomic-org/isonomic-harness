// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rewind modes and undoing a rewind (AGT-19).

mod common_agents;

use common_agents::*;
use harness_core::*;
use harness_host::user_actions::Target;
use harness_host::{HostError, RewindReport};
use harness_loop::notice::FILES_REWOUND;
use harness_policy::UserActionToken;

/// Turn 1 reads a.txt; turn 2 writes b.txt "new" and edits a.txt from
/// "one" to "two". The session and turn 2.
fn two_turns(b: &Bench) -> (SessionId, TurnId) {
    let s = b.create();
    b.m.model
        .calls(&[("read_file", r#"{"path":"Design/a.txt"}"#)]);
    b.m.model.text("It says one.");
    b.send(&s, "What does a.txt say?");
    b.m.model
        .calls(&[("write_file", r#"{"path":"Design/b.txt","text":"new"}"#)]);
    let edit = r#"{"path":"Design/a.txt","find":"one","replace":"two"}"#;
    b.m.model.calls(&[("edit_file", edit)]);
    b.m.model.text("Done.");
    b.send(&s, "Write b.txt and change a.txt.");
    let turn = b.m.log(&s).into_iter().rev().find_map(|e| e.turn);
    (s, turn.expect("turn 2"))
}

fn token(b: &Bench, s: &SessionId, before: &TurnId, what: RewindWhat) -> UserActionToken {
    let target = Target::Rewind {
        before: before.clone(),
        what,
    };
    b.m.action_token(&b.app, s, target)
}

fn rewind(b: &Bench, s: &SessionId, before: &TurnId, what: RewindWhat) -> RewindReport {
    let t = token(b, s, before, what.clone());
    let report =
        b.m.block_on(b.m.host.rewind_session(&b.app, s, before, what, &t));
    b.m.run();
    report.expect("the rewind")
}

// T-AGT-19-1
#[test]
fn files_mode_keeps_the_session_and_adds_one_notice() {
    let b = bench(&[("a.txt", "one")], "");
    let (s, turn) = two_turns(&b);
    let report = rewind(&b, &s, &turn, RewindWhat::Files);
    assert_eq!(report.session, s);
    assert_eq!(b.fs.get("f1", "b.txt"), None);
    let seen = b.m.model.seen().len();
    b.m.model.text("Going on.");
    b.send(&s, "go on");
    let requests = b.m.model.seen();
    let first = &requests[seen].request;
    let bytes = String::from_utf8(first.bytes()).unwrap();
    assert_eq!(bytes.matches(FILES_REWOUND).count(), 1);
}

// T-AGT-19-2
#[test]
fn conversation_mode_touches_no_file() {
    let b = bench(&[("a.txt", "one")], "");
    let (s, turn) = two_turns(&b);
    let report = rewind(&b, &s, &turn, RewindWhat::Conversation);
    assert_eq!(b.fs.get("f1", "b.txt").as_deref(), Some("new"));
    assert_ne!(report.session, s);
    let reason =
        b.m.log(&report.session)
            .into_iter()
            .find_map(|e| match e.event {
                Event::Forked(f) => Some(f.reason),
                _ => None,
            });
    assert_eq!(reason, Some(ForkReason::Rewind));
    assert_eq!(report.undone, Vec::<CallId>::new());
}

// T-AGT-19-3
#[test]
fn undo_of_a_rewind_restores_the_files() {
    let b = bench(&[("a.txt", "one")], "");
    let (s, turn) = two_turns(&b);
    let done = rewind(&b, &s, &turn, RewindWhat::Both);
    assert_eq!(b.fs.get("f1", "b.txt"), None);
    assert_eq!(b.fs.get("f1", "a.txt").as_deref(), Some("one"));
    let id = done.rewind.expect("the rewind's id");
    let undo = |id: &str| {
        let target = Target::RewindUndo { rewind: id.into() };
        let t = b.m.action_token(&b.app, &done.session, target);
        let got =
            b.m.block_on(b.m.host.rewind_undo(&b.app, &done.session, id, &t));
        b.m.run();
        got
    };
    let back = undo(&id).expect("the undo");
    assert_eq!(back.undone.len(), 2);
    assert_eq!(b.fs.get("f1", "b.txt").as_deref(), Some("new"));
    assert_eq!(b.fs.get("f1", "a.txt").as_deref(), Some("two"));
    assert_eq!(undo(&id), Err(HostError::NotFound));
}

// T-AGT-19-4
#[test]
fn token_for_one_mode_does_not_work_for_another() {
    let b = bench(&[("a.txt", "one")], "");
    let (s, turn) = two_turns(&b);
    let t = token(&b, &s, &turn, RewindWhat::Conversation);
    let h = &b.m.host;
    let got =
        b.m.block_on(h.rewind_session(&b.app, &s, &turn, RewindWhat::Both, &t));
    assert_eq!(got, Err(HostError::MissingUserAction));
    assert_eq!(b.fs.get("f1", "b.txt").as_deref(), Some("new"));
    assert_eq!(b.fs.get("f1", "a.txt").as_deref(), Some("two"));
}

// A rewind of both whose file walk fails after the fork is made still
// records the rewind in the fork, so the fork is not left unexplained.
#[test]
fn a_failed_walk_still_records_the_rewind_in_its_fork() {
    let b = bench(&[("a.txt", "one")], "");
    let (s, turn) = two_turns(&b);
    b.fs.unlink("chat", "f1");
    let what = RewindWhat::Both;
    let t = token(&b, &s, &turn, what.clone());
    let got =
        b.m.block_on(b.m.host.rewind_session(&b.app, &s, &turn, what, &t));
    b.m.run();
    assert!(matches!(got, Err(HostError::Tool { .. })), "{got:?}");
    let filter = harness_host::SessionFilter::default();
    let page = b.m.block_on(b.m.host.list_sessions(&b.app, filter));
    let ids: Vec<SessionId> = page.unwrap().items.into_iter().map(|i| i.id).collect();
    let fork = ids.into_iter().find(|id| id != &s).expect("the fork");
    assert_eq!(b.count(&fork, "session.rewind"), 1);
}
