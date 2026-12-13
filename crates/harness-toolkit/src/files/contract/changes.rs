// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract's rows on changes and their undo: undos in reverse order,
//! a write that expects what was read, changes kept per session, undos
//! out of order, and what a purge drops.

use super::*;

/// Invariant 7: changes, then their undos in reverse order, leave the
/// folder as it began.
pub(super) fn every_change_can_be_undone<B: Bench>(make: &impl Fn() -> B) {
    let b = arranged(make);
    let app = AppId::from("chat");
    let before = b.snapshot("f1");
    let notes = at("chat", "f1", "Design", "notes.md");
    let new = at("chat", "f1", "Design", "made/new.md");
    let moved = at("chat", "f1", "Design", "made/moved.md");
    let icons = at("chat", "f1", "Design", "icons");
    wait(b.write(&notes, "changed", false, None, &call(1))).expect("replace");
    wait(b.write(&notes, " more", true, None, &call(2))).expect("append");
    wait(b.write(&new, "new", false, None, &call(3))).expect("create");
    wait(b.rename(&new, &moved, &call(4))).expect("move");
    wait(b.trash(&icons, &call(5))).expect("trash");
    assert_ne!(b.snapshot("f1"), before);
    // Another app cannot undo this app's call.
    wait(b.undo(&AppId::from("other"), &call(5))).expect("nothing to undo");
    assert_eq!(
        err(wait(
            b.read(&at("chat", "f1", "Design", "icons/home.svg"), 9)
        )),
        code::NOT_FOUND
    );
    for n in (1..=5).rev() {
        wait(b.undo(&app, &call(n))).expect("undo");
    }
    assert_eq!(b.snapshot("f1"), before);
}

/// A write that names the text it read happens only while the file still
/// holds it, all or nothing, and stays undoable.
pub(super) fn a_write_that_expects_what_was_read<B: Bench>(make: &impl Fn() -> B) {
    let b = arranged(make);
    let app = AppId::from("chat");
    let notes = at("chat", "f1", "Design", "notes.md");
    let read = wait(b.read(&notes, 1 << 20)).expect("read");
    // Another session changes the file between the read and the write.
    wait(b.write(&notes, "theirs\n", false, None, &call_in("s2", 1))).expect("their write");
    let before = b.snapshot("f1");
    for (append, n) in [(false, 1), (true, 2)] {
        let stale = wait(b.write(&notes, "mine\n", append, Some(&read), &call(n)));
        assert_eq!(err(stale), code::CHANGED);
    }
    assert_eq!(b.snapshot("f1"), before, "a refused write changes nothing");
    // It kept nothing for undo: after another change, its undo neither
    // puts anything back nor waits, and the other change still undoes.
    wait(b.write(&notes, "theirs 2\n", false, None, &call_in("s2", 2))).expect("their write");
    for n in [1, 2] {
        wait(b.undo(&app, &call(n))).expect("nothing to undo");
    }
    assert_eq!(wait(b.read(&notes, 99)).as_deref(), Ok("theirs 2\n"));
    wait(b.undo(&app, &call_in("s2", 2))).expect("undo");
    assert_eq!(b.snapshot("f1"), before);
    // A file that is gone no longer holds what was read.
    let gone = at("chat", "f1", "Design", "gone.md");
    assert_eq!(
        err(wait(b.write(&gone, "x", false, Some(""), &call(3)))),
        code::CHANGED
    );
    assert_eq!(wait(b.stat(&gone)), Ok(None));
    // The text it holds now: the write happens, and its undo works.
    let now = wait(b.read(&notes, 1 << 20)).expect("read");
    wait(b.write(&notes, "mine\n", false, Some(&now), &call(4))).expect("a matching write");
    assert_eq!(wait(b.read(&notes, 99)).as_deref(), Ok("mine\n"));
    wait(b.undo(&app, &call(4))).expect("undo");
    assert_eq!(b.snapshot("f1"), before);
    // An append that expects what was read adds to exactly that text.
    wait(b.write(&notes, "more\n", true, Some(&now), &call(5))).expect("a matching append");
    assert_eq!(wait(b.read(&notes, 99)), Ok(format!("{now}more\n")));
    // What `read` returns is what is compared, line endings and a byte
    // order mark included.
    let crlf = at("chat", "f1", "Design", "crlf.txt");
    b.put("f1", "crlf.txt", "\u{feff}one\r\ntwo\r\n");
    let held = wait(b.read(&crlf, 99)).expect("read");
    for near in ["one\ntwo\n", "one\r\ntwo\r\n", "\u{feff}one\ntwo\n"] {
        let refused = wait(b.write(&crlf, "x", false, Some(near), &call(7)));
        assert_eq!(err(refused), code::CHANGED, "{near:?}");
    }
    assert_eq!(wait(b.read(&crlf, 99)).as_deref(), Ok(held.as_str()));
    wait(b.write(&crlf, "\u{feff}one\r\n2\r\n", false, Some(&held), &call(6))).expect("write");
    let written = wait(b.read(&crlf, 99));
    assert_eq!(written.as_deref(), Ok("\u{feff}one\r\n2\r\n"));
    wait(b.undo(&app, &call(5))).expect("undo");
    wait(b.undo(&app, &call_in("s2", 1))).expect("their first write undoes too");
    assert_eq!(wait(b.read(&notes, 1 << 20)), Ok(read));
}

/// Call ids restart in every session: two sessions' changes with the same
/// call id are two changes, and undoing one leaves the other.
pub(super) fn changes_are_kept_per_session<B: Bench>(make: &impl Fn() -> B) {
    let b = arranged(make);
    let app = AppId::from("chat");
    let notes = at("chat", "f1", "Design", "notes.md");
    let home = at("chat", "f1", "Design", "icons/home.svg");
    wait(b.write(&notes, "first", false, None, &call_in("s1", 1))).expect("one session");
    wait(b.write(&home, "second", false, None, &call_in("s2", 1))).expect("another session");
    wait(b.undo(&app, &call_in("s2", 1))).expect("undo");
    assert_eq!(wait(b.read(&notes, 99)).expect("read"), "first");
    assert_eq!(wait(b.read(&home, 99)).expect("read"), "<svg/>");
    wait(b.undo(&app, &call_in("s1", 1))).expect("undo");
    assert_eq!(wait(b.read(&notes, 99)).expect("read"), "one\ntwo\n");

    // An undo puts back only what its change touched: undoing the earlier
    // change leaves a later one elsewhere in the folder, for a write, a
    // move and a trash alike.
    let b = arranged(make);
    let before = b.snapshot("f1");
    let made = at("chat", "f1", "Design", "new/a.md");
    let moved = at("chat", "f1", "Design", "moved.md");
    wait(b.write(&made, "a", false, None, &call_in("s1", 1))).expect("write");
    wait(b.rename(&notes, &moved, &call_in("s2", 1))).expect("move");
    wait(b.undo(&app, &call_in("s1", 1))).expect("undo");
    assert_eq!(err(wait(b.read(&made, 99))), code::NOT_FOUND);
    assert_eq!(wait(b.read(&moved, 99)).expect("read"), "one\ntwo\n");
    wait(b.trash(&home, &call_in("s1", 2))).expect("trash");
    wait(b.undo(&app, &call_in("s2", 1))).expect("undo");
    assert_eq!(wait(b.read(&notes, 99)).expect("read"), "one\ntwo\n");
    assert_eq!(err(wait(b.read(&home, 99))), code::NOT_FOUND);
    wait(b.undo(&app, &call_in("s1", 2))).expect("undo");
    assert_eq!(b.snapshot("f1"), before);
}

/// An undo whose places a later change touched is refused until that
/// change is undone, and changes nothing; then both undo cleanly. A folder
/// a change made goes with the last change in it to be undone. A purged
/// session's later change still holds the places it touched.
pub(super) fn an_undo_waits_for_a_later_change_on_its_places<B: Bench>(make: &impl Fn() -> B) {
    let b = arranged(make);
    let app = AppId::from("chat");
    let before = b.snapshot("f1");
    let notes = at("chat", "f1", "Design", "notes.md");
    wait(b.trash(&notes, &call_in("s1", 1))).expect("trash");
    wait(b.write(&notes, "new", false, None, &call_in("s2", 1))).expect("write");
    let refused = wait(b.undo(&app, &call_in("s1", 1)));
    assert_eq!(err(refused), code::CHANGED_SINCE);
    assert_eq!(wait(b.read(&notes, 99)).expect("read"), "new");
    wait(b.undo(&app, &call_in("s2", 1))).expect("undo");
    wait(b.undo(&app, &call_in("s1", 1))).expect("undo");
    assert_eq!(b.snapshot("f1"), before);
    // Out of order on different places is fine, and leaves no folder.
    let a = at("chat", "f1", "Design", "new/a.md");
    let other = at("chat", "f1", "Design", "new/b.md");
    wait(b.write(&a, "a", false, None, &call_in("s1", 2))).expect("write");
    wait(b.write(&other, "b", false, None, &call_in("s2", 2))).expect("write");
    wait(b.undo(&app, &call_in("s1", 2))).expect("undo");
    wait(b.undo(&app, &call_in("s2", 2))).expect("undo");
    assert_eq!(b.snapshot("f1"), before);
    // A purged session's change cannot be undone, so the earlier one
    // under it cannot be either.
    wait(b.write(&notes, "x", false, None, &call_in("s1", 3))).expect("write");
    wait(b.write(&notes, "y", false, None, &call_in("s3", 1))).expect("write");
    wait(b.forget(&[SessionId::from("s3")])).expect("forget");
    let refused = wait(b.undo(&app, &call_in("s1", 3)));
    assert_eq!(err(refused), code::CHANGED_SINCE);
    assert_eq!(wait(b.read(&notes, 99)).expect("read"), "y");
}

/// A purged session's changes stay, and what was kept to undo them goes.
pub(super) fn forgetting_a_session_drops_what_was_kept_for_its_undo<B: Bench>(
    make: &impl Fn() -> B,
) {
    let b = arranged(make);
    let app = AppId::from("chat");
    let notes = at("chat", "f1", "Design", "notes.md");
    let home = at("chat", "f1", "Design", "icons/home.svg");
    wait(b.write(&notes, "first", false, None, &call_in("s1", 1))).expect("one session");
    wait(b.write(&home, "second", false, None, &call_in("s2", 1))).expect("another session");
    wait(b.forget(&[SessionId::from("s1")])).expect("forget");
    // The forgotten session's undo finds nothing and changes nothing.
    wait(b.undo(&app, &call_in("s1", 1))).expect("undo");
    assert_eq!(wait(b.read(&notes, 99)).expect("read"), "first");
    // The other session's change can still be undone.
    wait(b.undo(&app, &call_in("s2", 1))).expect("undo");
    assert_eq!(wait(b.read(&home, 99)).expect("read"), "<svg/>");
    // Forgetting again, or a session that changed nothing, is fine.
    wait(b.forget(&[SessionId::from("s1"), SessionId::from("s9")])).expect("forget");
}
