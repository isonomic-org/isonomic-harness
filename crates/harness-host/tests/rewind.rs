// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rewind (AGT-18): back to before a turn, with its file changes put
//! back newest first, a change the person made since kept, and nothing
//! done without a fresh token for exactly that rewind.

mod common_agents;

use common_agents::*;
use harness_core::*;
use harness_host::user_actions::Target;
use harness_host::{HostError, KeptChange, KeptWhy, RewindReport, SessionFilter};
use harness_policy::UserActionToken;

/// Turn 1 reads a.txt; turn 2 writes b.txt, edits a.txt to "two" and
/// moves it to c.txt. The session and turn 2.
pub fn two_turns(b: &Bench, moved: bool) -> (SessionId, TurnId) {
    let s = b.create();
    b.m.model
        .calls(&[("read_file", r#"{"path":"Design/a.txt"}"#)]);
    b.m.model.text("It says one.");
    b.send(&s, "What does a.txt say?");
    b.m.model
        .calls(&[("write_file", r#"{"path":"Design/b.txt","text":"new"}"#)]);
    let edit = r#"{"path":"Design/a.txt","find":"one","replace":"two"}"#;
    b.m.model.calls(&[("edit_file", edit)]);
    if moved {
        let mv = r#"{"from":"Design/a.txt","to":"Design/c.txt"}"#;
        b.m.model.calls(&[("move_path", mv)]);
    }
    b.m.model.text("Done.");
    b.send(&s, "Write b.txt, change a.txt and move it.");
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

fn rewind(b: &Bench, s: &SessionId, before: &TurnId, t: &UserActionToken) -> RewindReport {
    let h = &b.m.host;
    let report =
        b.m.block_on(h.rewind_session(&b.app, s, before, RewindWhat::Both, t));
    b.m.run();
    report.expect("the rewind")
}

/// The folder's files and their text.
fn folder(b: &Bench) -> Vec<(String, String)> {
    let names = ["a.txt", "b.txt", "c.txt"];
    let held = names
        .iter()
        .filter_map(|n| b.fs.get("f1", n).map(|t| (n.to_string(), t)));
    held.collect()
}

// T-AGT-18-1
#[test]
fn rewind_restores_the_folder_byte_for_byte() {
    let b = bench(&[("a.txt", "one")], "");
    let (s, turn) = two_turns(&b, true);
    assert_eq!(
        folder(&b),
        [
            ("b.txt".into(), "new".into()),
            ("c.txt".into(), "two".into())
        ]
    );
    let before = b.m.log(&s);
    let t = token(&b, &s, &turn, RewindWhat::Both);
    let report = rewind(&b, &s, &turn, &t);
    assert_eq!(folder(&b), [("a.txt".to_owned(), "one".to_owned())]);
    assert_eq!(report.undone.len(), 3);
    assert_eq!(report.kept, Vec::new());
    assert_eq!((report.not_reversible, report.stopped), (0, 0));
    assert_eq!(report.rewind.as_deref(), Some("rwd_0001"));
    assert_ne!(report.session, s);
    let fork = b.m.log(&report.session);
    let reason = fork.iter().find_map(|e| match &e.event {
        Event::Forked(f) => Some(f.reason.clone()),
        _ => None,
    });
    assert_eq!(reason, Some(ForkReason::Rewind));
    assert!(fork.iter().all(|e| e.turn.as_ref() != Some(&turn)));
    assert!(matches!(
        fork.last().map(|e| &e.event),
        Some(Event::Rewound(_))
    ));
    assert_eq!(b.m.log(&s), before);
}

// T-AGT-18-2
#[test]
fn a_file_the_person_changed_is_kept() {
    let b = bench(&[("a.txt", "one")], "");
    let s = b.create();
    let edit = r#"{"path":"Design/a.txt","find":"one","replace":"two"}"#;
    b.m.model.calls(&[("edit_file", edit)]);
    b.m.model.text("Done.");
    b.send(&s, "Change a.txt.");
    let turn =
        b.m.log(&s)
            .into_iter()
            .find_map(|e| e.turn)
            .expect("a turn");
    b.fs.put("f1", "a.txt", "mine");
    let t = token(&b, &s, &turn, RewindWhat::Both);
    let report = rewind(&b, &s, &turn, &t);
    assert_eq!(b.fs.get("f1", "a.txt").as_deref(), Some("mine"));
    assert_eq!(report.undone, Vec::<CallId>::new());
    let call = b.results(&s).pop().expect("the edit").call;
    let want = KeptChange {
        call,
        path: "Design/a.txt".into(),
        why: KeptWhy::ChangedSince,
    };
    assert_eq!(report.kept, vec![want]);
}

// T-AGT-18-3
#[test]
fn rewind_needs_a_matching_fresh_token() {
    let b = bench(&[("a.txt", "one")], "");
    let (s, turn) = two_turns(&b, false);
    let h = &b.m.host;
    let old = token(&b, &s, &turn, RewindWhat::Both);
    b.m.advance(121_000);
    let list = || {
        b.m.block_on(h.list_sessions(&b.shell, SessionFilter::default()))
            .unwrap()
    };
    let refused = |tokens: &[UserActionToken]| {
        let (files, sessions) = (folder(&b), list().items.len());
        for t in tokens {
            let got =
                b.m.block_on(h.rewind_session(&b.app, &s, &turn, RewindWhat::Both, t));
            assert_eq!(got, Err(HostError::MissingUserAction), "{t:?}");
        }
        assert_eq!(folder(&b), files);
        assert_eq!(list().items.len(), sessions);
    };
    refused(&[
        UserActionToken("ua-made".into()),
        token(&b, &s, &TurnId::from("trn_0003"), RewindWhat::Both),
        token(&b, &s, &turn, RewindWhat::Files),
        old,
    ]);
    // A token is spent by the rewind it was minted for.
    let used = token(&b, &s, &turn, RewindWhat::Both);
    rewind(&b, &s, &turn, &used);
    refused(&[used]);
}

// T-AGT-18-4
#[test]
fn preview_changes_nothing_and_matches() {
    let b = bench(&[("a.txt", "one")], "");
    let (s, turn) = two_turns(&b, true);
    let files = folder(&b);
    let sessions = b.m.store.sessions().len();
    let h = &b.m.host;
    let preview =
        b.m.block_on(h.rewind_preview(&b.app, &s, &turn, RewindWhat::Both));
    let preview = preview.expect("the preview");
    assert_eq!(folder(&b), files);
    assert_eq!(b.m.store.sessions().len(), sessions);
    assert_eq!(preview.rewind, None);
    let t = token(&b, &s, &turn, RewindWhat::Both);
    let report = rewind(&b, &s, &turn, &t);
    let parts = |r: &RewindReport| {
        (
            r.undone.clone(),
            r.kept.clone(),
            r.not_reversible,
            r.stopped,
        )
    };
    assert_eq!(parts(&preview), parts(&report));
}
