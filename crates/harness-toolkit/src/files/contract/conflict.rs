// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The undo rows for places changed some other way since a change: by
//! another app, or outside the engine.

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
    wait(b.write(&notes, "mine", false, &call_in("s1", 1))).expect("write");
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
    // A move, then a file added in the folder where it went.
    let icons = at("chat", "f1", "Design", "icons");
    let art = at("chat", "f1", "Design", "art");
    wait(b.rename(&icons, &art, &call_in("s1", 3))).expect("move");
    b.put("f1", "art/extra.svg", "<extra/>");
    let before = b.snapshot("f1");
    assert_eq!(
        err(wait(b.undo(&app, &call_in("s1", 3)))),
        code::UNDO_CONFLICT
    );
    assert_eq!(b.snapshot("f1"), before);
}
