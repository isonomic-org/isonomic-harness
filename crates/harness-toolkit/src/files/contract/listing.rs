// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract's row for [`FileSystem::changes`]: the list a chat's undo
//! picks from.

use super::*;
use crate::files::{Change, ChangeKind, ChangeState};

fn ids(list: &[Change]) -> Vec<(String, String)> {
    list.iter()
        .map(|c| (c.by.session.to_string(), c.by.call.to_string()))
        .collect()
}

/// Undo `c` and check the result is what its state said.
fn undo_agrees<B: Bench>(b: &B, app: &AppId, c: &Change) {
    let before = b.snapshot(&c.folder);
    let done = wait(b.undo(app, &c.by));
    match &c.state {
        ChangeState::Undoable => done.expect("an undoable change undoes"),
        ChangeState::Blocked(_) => {
            assert_eq!(err(done), code::CHANGED_SINCE);
            assert_eq!(
                b.snapshot(&c.folder),
                before,
                "a refused undo changes nothing"
            );
        }
        ChangeState::Conflict(_) => {
            assert_eq!(err(done), code::UNDO_CONFLICT);
            assert_eq!(
                b.snapshot(&c.folder),
                before,
                "a refused undo changes nothing"
            );
        }
        ChangeState::NotKept => {
            assert_eq!(err(done), code::NOT_UNDOABLE);
            assert_eq!(
                b.snapshot(&c.folder),
                before,
                "a refused undo changes nothing"
            );
        }
    }
}

/// Undo `by` as the list says now, if it is listed.
fn undo_fresh<B: Bench>(b: &B, app: &AppId, by: &ChangeId) {
    let list = wait(b.changes(app, &by.session, 32));
    if let Some(c) = list.iter().find(|c| c.by == *by) {
        undo_agrees(b, app, c);
    }
}

/// `changes` lists one session's changes that are not undone, newest
/// first, at most `max`, never another session's or app's; each state
/// agrees with what `undo` then does, and an undone change leaves the
/// list. A service that lists nothing (the default) offers no undo from
/// the chat, and the row has nothing more to check.
pub(super) fn changes_are_listed_newest_first<B: Bench>(make: &impl Fn() -> B) {
    let b = arranged(make);
    let app = AppId::from("chat");
    let s1 = SessionId::from("s1");
    let before = b.snapshot("f1");
    let notes = at("chat", "f1", "Design", "notes.md");
    let new = at("chat", "f1", "Design", "icons/new.md");
    let moved = at("chat", "f1", "Design", "moved.md");
    let home = at("chat", "f1", "Design", "icons/home.svg");
    wait(b.write(&notes, "a", false, None, &call(1))).expect("write");
    wait(b.write(&new, "n", false, None, &call(2))).expect("create");
    wait(b.write(&notes, "b", false, None, &call_in("s2", 1))).expect("another session");
    wait(b.rename(&new, &moved, &call(3))).expect("move");
    wait(b.trash_with(&home, &call(4), false)).expect("trash, keeping nothing");
    let all = wait(b.changes(&app, &s1, 32));
    if all.is_empty() {
        return;
    }
    let mine: Vec<(String, String)> = (1..=4)
        .rev()
        .map(|n| ("s1".to_owned(), call(n).call.to_string()))
        .collect();
    assert_eq!(ids(&all), mine, "newest first, this session only");
    assert_eq!(ids(&wait(b.changes(&app, &s1, 2))), mine[..2]);
    assert!(wait(b.changes(&AppId::from("other"), &s1, 32)).is_empty());
    let theirs = wait(b.changes(&app, &SessionId::from("s2"), 32));
    assert_eq!(ids(&theirs), [("s2".to_owned(), call(1).call.to_string())]);
    let (trash, mv, made, first) = (&all[0], &all[1], &all[2], &all[3]);
    assert_eq!(trash.what, ChangeKind::Trash);
    assert_eq!((mv.what, mv.folder.as_str()), (ChangeKind::Move, "f1"));
    assert_eq!(mv.paths, ["icons/new.md", "moved.md"]);
    assert_eq!(mv.existed, [true, false]);
    assert_eq!(
        (made.what, made.existed.as_slice()),
        (ChangeKind::Write, &[false][..])
    );
    assert_eq!(mv.state, ChangeState::Undoable);
    assert!(
        matches!(made.state, ChangeState::Blocked(_)),
        "the move touched it"
    );
    assert_eq!(first.state, ChangeState::Blocked("notes.md".into()));
    assert!(matches!(
        trash.state,
        ChangeState::NotKept | ChangeState::Undoable
    ));
    for n in [1, 4, 3, 2] {
        undo_fresh(&b, &app, &call(n));
    }
    // The move and the write it held are undone and gone; the other
    // session's change still holds the first.
    let now = wait(b.changes(&app, &s1, 32));
    assert!(now.iter().all(|c| c.by != call(3) && c.by != call(2)));
    wait(b.undo(&app, &call_in("s2", 1))).expect("undo");
    for n in [4, 1] {
        undo_fresh(&b, &app, &call(n));
    }
    let left = wait(b.changes(&app, &s1, 32));
    assert!(
        left.iter().all(|c| c.state == ChangeState::NotKept),
        "{left:?}"
    );
    if left.is_empty() {
        assert_eq!(b.snapshot("f1"), before);
    }
    // A change whose file was edited outside since is listed in conflict.
    wait(b.write(&notes, "mine", false, None, &call(6))).expect("write");
    b.put("f1", "notes.md", "theirs");
    let listed = wait(b.changes(&app, &s1, 32));
    let c = listed.iter().find(|c| c.by == call(6)).expect("listed");
    assert_eq!(c.state, ChangeState::Conflict("notes.md".into()));
    undo_agrees(&b, &app, c);
    // A forgotten session lists nothing that can be undone.
    wait(b.write(&notes, "c", false, None, &call(5))).expect("write");
    wait(b.forget(std::slice::from_ref(&s1))).expect("forget");
    let forgotten = wait(b.changes(&app, &s1, 32));
    assert!(forgotten.iter().all(|c| c.state == ChangeState::NotKept));
}
