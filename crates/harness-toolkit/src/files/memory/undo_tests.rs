// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Undo cases of [`MemoryFs`] beyond the files contract.

use super::super::super::contract::wait;
use super::super::super::{ChangeId, FileSystem, Place};
use super::MemoryFs;
use harness_core::kits::files_errors as code;
use harness_core::{AppId, CallId, SessionId};

fn at(path: &str) -> Place {
    Place {
        app: AppId::from("chat"),
        folder: "f1".into(),
        label: "Design".into(),
        read_only: false,
        path: path.into(),
    }
}

fn by(session: &str) -> ChangeId {
    ChangeId {
        session: SessionId::from(session),
        call: CallId::from("c1"),
    }
}

/// An empty folder trashed by an earlier change is not handed to a
/// later change that made it again: it comes back with the earlier
/// change's undo, whatever the order of the later undos.
#[test]
fn a_folder_that_was_there_before_comes_back() {
    let fs = MemoryFs::new();
    fs.link("chat", "f1", "Design", false);
    fs.mkdir("f1", "old");
    let before = fs.snapshot("f1");
    wait(fs.trash(&at("old"), &by("s1"))).unwrap();
    wait(fs.write(&at("old/a.md"), "a", false, None, &by("s2"))).unwrap();
    wait(fs.write(&at("old/b.md"), "b", false, None, &by("s3"))).unwrap();
    for s in ["s2", "s3", "s1"] {
        wait(fs.undo(&AppId::from("chat"), &by(s))).unwrap();
    }
    assert_eq!(fs.snapshot("f1"), before);
}

/// A folder above a trashed file made a file outside the engine: the
/// undo would put the file inside a file, so it is refused.
#[test]
fn an_undo_never_puts_a_file_inside_a_file() {
    let fs = MemoryFs::new();
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "d/a.md", "a");
    wait(fs.trash(&at("d/a.md"), &by("s1"))).unwrap();
    fs.put("f1", "d", "file now");
    let before = fs.snapshot("f1");
    let refused = wait(fs.undo(&AppId::from("chat"), &by("s1")));
    assert_eq!(refused.unwrap_err().code, code::UNDO_CONFLICT);
    assert_eq!(fs.snapshot("f1"), before);
}

/// A folder the first change made, emptied by a later change that
/// moved or trashed what was in it, stays for that change's undo, in
/// either way out.
#[test]
fn a_folder_stays_for_a_later_change_that_emptied_it() {
    for mv in [false, true] {
        let fs = MemoryFs::new();
        fs.link("chat", "f1", "Design", false);
        let before = fs.snapshot("f1");
        wait(fs.write(&at("new/a.md"), "a", false, None, &by("s1"))).unwrap();
        wait(fs.write(&at("new/q.md"), "q", false, None, &by("s3"))).unwrap();
        let (q, to) = (at("new/q.md"), at("q.md"));
        match mv {
            true => wait(fs.rename(&q, &to, &by("s2"))).unwrap(),
            false => wait(fs.trash(&q, &by("s2"))).unwrap(),
        }
        for s in ["s1", "s2", "s3"] {
            wait(fs.undo(&AppId::from("chat"), &by(s))).unwrap();
        }
        assert_eq!(fs.snapshot("f1"), before, "move: {mv}");
    }
}

/// An undo told to overwrite puts back over an outside edit, moves
/// the edited text to the Trash and is noted with it; one that needed
/// no overwrite is not. A folder above made a
/// file is still refused: nothing can go inside a file.
#[test]
fn an_undo_that_overwrites_is_noted() {
    let fs = MemoryFs::new();
    let app = AppId::from("chat");
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "one");
    let mut two = by("s2");
    two.call = CallId::from("c2");
    wait(fs.write(&at("notes.md"), "mine", false, None, &by("s1"))).unwrap();
    fs.put("f1", "notes.md", "theirs");
    wait(fs.undo_with(&app, &by("s1"), true)).unwrap();
    assert_eq!(fs.get("f1", "notes.md").as_deref(), Some("one"));
    assert_eq!(fs.trashed(), ["f1/notes.md"]);
    let noted = vec![(by("s1"), vec!["notes.md".to_owned()])];
    wait(fs.write(&at("b.md"), "b", false, None, &two)).unwrap();
    wait(fs.undo_with(&app, &two, true)).unwrap();
    assert_eq!(fs.overwritten(), noted);
    fs.put("f1", "d/a.md", "a");
    wait(fs.trash(&at("d/a.md"), &by("s3"))).unwrap();
    fs.put("f1", "d", "file now");
    let refused = wait(fs.undo_with(&app, &by("s3"), true));
    assert_eq!(refused.unwrap_err().code, code::UNDO_CONFLICT);
    assert_eq!(fs.get("f1", "d").as_deref(), Some("file now"));
    assert_eq!(fs.overwritten(), noted);
}

/// A folder trashed, and a new file put where it was: told to
/// overwrite, the undo moves what is there now to the Trash, never
/// away, brings the folder back, and is noted with what it moved.
#[test]
fn an_undo_told_to_overwrite_trashes_what_was_added_since() {
    let fs = MemoryFs::new();
    let app = AppId::from("chat");
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "d/a.md", "a");
    fs.put("f1", "keep.md", "k");
    let before = fs.snapshot("f1");
    wait(fs.trash(&at("d"), &by("s1"))).unwrap();
    assert_eq!(fs.trashed(), ["f1/d"]);
    fs.put("f1", "d/new.md", "added");
    let refused = wait(fs.undo(&app, &by("s1"))).unwrap_err();
    assert_eq!(refused.code, code::UNDO_CONFLICT);
    wait(fs.undo_with(&app, &by("s1"), true)).unwrap();
    assert_eq!(fs.snapshot("f1"), before);
    // The folder that came back left the Trash; what was added went in.
    assert_eq!(fs.trashed(), ["f1/d"]);
    let noted = vec![(by("s1"), vec!["d".to_owned()])];
    assert_eq!(fs.overwritten(), noted);
    // A file put where a trashed file was goes alone.
    wait(fs.trash(&at("keep.md"), &by("s2"))).unwrap();
    fs.put("f1", "keep.md", "theirs");
    wait(fs.undo_with(&app, &by("s2"), true)).unwrap();
    assert_eq!(fs.get("f1", "keep.md").as_deref(), Some("k"));
    assert_eq!(fs.trashed(), ["f1/d", "f1/keep.md"]);
}

/// A folder above a trashed file removed outside: a plain undo is
/// refused, and one told to overwrite makes the folder again.
#[test]
fn an_undo_told_to_overwrite_makes_a_removed_folder_again() {
    let fs = MemoryFs::new();
    let app = AppId::from("chat");
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "d/e/a.md", "a");
    let before = fs.snapshot("f1");
    wait(fs.trash(&at("d/e/a.md"), &by("s1"))).unwrap();
    fs.state()
        .nodes
        .retain(|(_, p), _| p != "d" && !p.starts_with("d/"));
    let refused = wait(fs.undo(&app, &by("s1"))).unwrap_err();
    assert_eq!(refused.code, code::UNDO_CONFLICT);
    assert!(
        refused.message.contains("Design/d/e was removed"),
        "{}",
        refused.message
    );
    wait(fs.undo_with(&app, &by("s1"), true)).unwrap();
    assert_eq!(fs.snapshot("f1"), before);
    // Only a folder came back: nothing was overwritten.
    assert!(fs.overwritten().is_empty());
}

/// All or nothing: a file moved out of `e`, written to where it went,
/// and a file put at `e`. The undo cannot go back inside a file, so it
/// is refused even told to overwrite, and the other end is untouched.
#[test]
fn an_undo_told_to_overwrite_checks_both_ends_first() {
    let fs = MemoryFs::new();
    let app = AppId::from("chat");
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "e/x.md", "x");
    wait(fs.rename(&at("e/x.md"), &at("y.md"), &by("s1"))).unwrap();
    fs.put("f1", "y.md", "written since");
    fs.put("f1", "e", "a file now");
    let before = fs.snapshot("f1");
    let refused = wait(fs.undo_with(&app, &by("s1"), true)).unwrap_err();
    assert_eq!(refused.code, code::UNDO_CONFLICT);
    assert!(
        refused.message.contains("Design/e is no longer a folder"),
        "{}",
        refused.message
    );
    assert_eq!(fs.snapshot("f1"), before);
    assert_eq!(fs.get("f1", "y.md").as_deref(), Some("written since"));
    assert!(fs.trashed().is_empty());
    assert!(fs.overwritten().is_empty());
}
