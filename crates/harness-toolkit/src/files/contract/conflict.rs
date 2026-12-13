// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The undo rows for places changed some other way since a change: by
//! another app, or outside the engine; and an undo told to overwrite.

use super::{arranged, at, call_in, err, wait, Bench};
use harness_core::kits::files_errors as code;
use harness_core::AppId;

/// An undo puts back what a change replaced only while its places still
/// hold exactly what the change left. Changed since, some other way, it
/// is refused with `files.undo_conflict` and changes nothing; put back as
/// the change left it, it undoes. A change elsewhere in the folder is no
/// conflict.
pub(super) fn an_undo_never_replaces_a_change_made_another_way<B: Bench>(make: &impl Fn() -> B) {
    let b = arranged(make);
    let app = AppId::from("chat");
    let notes = at("chat", "f1", "Design", "notes.md");
    // A write, then the file edited outside.
    wait(b.write(&notes, "mine", false, None, &call_in("s1", 1))).expect("write");
    b.put("f1", "notes.md", "theirs");
    assert_eq!(
        err(wait(b.undo(&app, &call_in("s1", 1)))),
        code::UNDO_CONFLICT
    );
    assert_eq!(wait(b.read(&notes, 99)).as_deref(), Ok("theirs"));
    // Edited back to what the change left: the undo goes through.
    b.put("f1", "notes.md", "mine");
    b.put("f1", "elsewhere.md", "unrelated");
    wait(b.undo(&app, &call_in("s1", 1))).expect("undo");
    assert_eq!(wait(b.read(&notes, 99)).as_deref(), Ok("one\ntwo\n"));
    // A trash, then something new put at the same path.
    let home = at("chat", "f1", "Design", "icons/home.svg");
    wait(b.trash(&home, &call_in("s1", 2))).expect("trash");
    b.put("f1", "icons/home.svg", "<new/>");
    assert_eq!(
        err(wait(b.undo(&app, &call_in("s1", 2)))),
        code::UNDO_CONFLICT
    );
    assert_eq!(wait(b.read(&home, 99)).as_deref(), Ok("<new/>"));
    // Told to overwrite, what was trashed comes back over it.
    wait(b.undo_with(&app, &call_in("s1", 2), true)).expect("overwrite");
    assert_eq!(wait(b.read(&home, 99)).as_deref(), Ok("<svg/>"));
    // A move, then a file added in the folder where it went.
    let icons = at("chat", "f1", "Design", "icons");
    let art = at("chat", "f1", "Design", "art");
    let start = b.snapshot("f1");
    wait(b.rename(&icons, &art, &call_in("s1", 3))).expect("move");
    b.put("f1", "art/extra.svg", "<extra/>");
    let before = b.snapshot("f1");
    assert_eq!(
        err(wait(b.undo(&app, &call_in("s1", 3)))),
        code::UNDO_CONFLICT
    );
    assert_eq!(b.snapshot("f1"), before);
    // Told to overwrite, the move is undone and the file added where it
    // went is gone with it.
    wait(b.undo_with(&app, &call_in("s1", 3), true)).expect("overwrite");
    assert_eq!(b.snapshot("f1"), start);
    an_undo_told_to_overwrite_puts_back_over_a_change_made_another_way(make);
}

/// `undo_with(.., overwrite: true)`, sent once the person confirms: the
/// places are put back over what was changed outside the engine since.
/// Only that refusal goes: a later change through the engine still holds
/// them with `files.changed_since`, and nothing changes.
fn an_undo_told_to_overwrite_puts_back_over_a_change_made_another_way<B: Bench>(
    make: &impl Fn() -> B,
) {
    let b = arranged(make);
    let app = AppId::from("chat");
    let notes = at("chat", "f1", "Design", "notes.md");
    wait(b.write(&notes, "mine", false, None, &call_in("s1", 1))).expect("write");
    b.put("f1", "notes.md", "theirs");
    let refused = wait(b.undo_with(&app, &call_in("s1", 1), false));
    assert_eq!(err(refused), code::UNDO_CONFLICT);
    wait(b.undo_with(&app, &call_in("s1", 1), true)).expect("overwrite");
    assert_eq!(wait(b.read(&notes, 99)).as_deref(), Ok("one\ntwo\n"));
    // A later change through the engine still comes first.
    wait(b.write(&notes, "a", false, None, &call_in("s1", 2))).expect("write");
    wait(b.write(&notes, "b", false, None, &call_in("s2", 1))).expect("write");
    b.put("f1", "notes.md", "outside");
    let refused = wait(b.undo_with(&app, &call_in("s1", 2), true));
    assert_eq!(err(refused), code::CHANGED_SINCE);
    assert_eq!(wait(b.read(&notes, 99)).as_deref(), Ok("outside"));
    // So do the permission checks: a folder unlinked, then read only.
    let home = at("chat", "f1", "Design", "icons/home.svg");
    wait(b.write(&home, "mine", false, None, &call_in("s1", 3))).expect("write");
    b.put("f1", "icons/home.svg", "theirs");
    b.unlink("chat", "f1");
    let refused = wait(b.undo_with(&app, &call_in("s1", 3), true));
    assert_eq!(err(refused), code::NOT_LINKED);
    b.link("chat", "f1", "Design", true);
    let refused = wait(b.undo_with(&app, &call_in("s1", 3), true));
    assert_eq!(err(refused), code::READ_ONLY);
    assert_eq!(wait(b.read(&home, 99)).as_deref(), Ok("theirs"));
}
