// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The suite's cases on ids, reach by shelf, deleting a shelf and the
//! person's switches.

use super::{expect, save, wait, write, Store};
use crate::*;

/// Ids are `m_` and a counter from 1; a deleted id is never given again.
pub(super) fn fresh_ids<S: Store>(s: &S) -> Result<(), String> {
    let one = save(s, write(&Place::user(), "Drinks tea.", 1))?.memory;
    let two = save(s, write(&Place::user(), "Reads at night.", 2))?.memory;
    let ids = (one.reference.id.as_str(), two.reference.id.as_str());
    expect(ids == ("m_1", "m_2"), || format!("ids {ids:?}"))?;
    expect(one.reference.revision == 1, || "not revision 1".into())?;
    wait(s.delete(&two.reference.id)).map_err(|e| e.to_string())?;
    let three = save(s, write(&Place::user(), "Runs on Sundays.", 3))?.memory;
    expect(three.reference.id.as_str() == "m_3", || {
        format!("after a delete: {}", three.reference.id)
    })
}

/// Deleting a shelf takes every memory within it and none outside.
pub(super) fn delete_all<S: Store>(s: &S) -> Result<(), String> {
    let mine = Place::app("a1", None);
    for (n, t) in ["Uses tabs.", "Ships on Fridays."].iter().enumerate() {
        save(s, write(&mine, t, n as Millis))?;
    }
    save(s, write(&Place::app("a2", None), "Uses spaces.", 3))?;
    let n = wait(s.delete_all(&mine)).map_err(|e| e.to_string())?;
    expect(n == 2, || format!("deleted {n}"))?;
    expect(wait(s.list(&mine)).is_empty(), || {
        "the shelf kept some".into()
    })?;
    let other = wait(s.list(&Place::app("a2", None))).len();
    expect(other == 1, || format!("the other shelf holds {other}"))
}

/// Another app's shelf neither lists, finds nor revises an app memory.
pub(super) fn app_scope<S: Store>(s: &S) -> Result<(), String> {
    let m = save(s, write(&Place::app("a1", None), "Prefers dark mode.", 1))?.memory;
    let other = Place::app("a2", None);
    expect(wait(s.list(&other)).is_empty(), || "listed for a2".into())?;
    let id = &m.reference.id;
    expect(wait(s.find(&other, id)).is_none(), || "found by a2".into())?;
    let mut w = write(&other, "Prefers light mode.", 2);
    w.replaces = Some(id.clone());
    let revised = wait(s.save(w));
    expect(revised.is_err(), || "a2 revised it".into())?;
    let mine = wait(s.find(&Place::app("a1", None), id));
    expect(mine.is_some(), || "a1 lost it".into())
}

/// The user's shelf is one, whichever app wrote to it; each app's grant
/// is the switches' to answer.
pub(super) fn user_scope<S: Store>(s: &S) -> Result<(), String> {
    save(s, write(&Place::user(), "Lives in Porto.", 1))?;
    save(s, write(&Place::user(), "Speaks Dutch.", 2))?;
    let all = wait(s.list(&Place::user())).len();
    expect(all == 2, || format!("the user's shelf holds {all}"))?;
    let granted = s.switches(&AppId::from("a1")).granted;
    expect(granted, || "a granted app reads as not granted".into())
}

/// One agent's notes are its own: another preset of the same app sees
/// none; the app's whole agent scope is not a shelf.
pub(super) fn notes_by_preset<S: Store>(s: &S) -> Result<(), String> {
    let p1 = Place::agent_of("a1", "p1");
    let note = save(s, write(&p1, "Tests live under tests/unit.", 1))?.memory;
    let p2 = Place::agent_of("a1", "p2");
    expect(wait(s.list(&p2)).is_empty(), || "p2 lists p1's note".into())?;
    let found = wait(s.find(&p2, &note.reference.id));
    expect(found.is_none(), || "p2 finds p1's note".into())?;
    expect(wait(s.list(&p1)).len() == 1, || "p1 lost its note".into())
}

/// A pause shows in every app's switches, and a resume clears it.
pub(super) fn switches_and_pause<S: Store>(s: &S) -> Result<(), String> {
    wait(s.pause(true)).map_err(|e| format!("pause refused: {}", e.message))?;
    for app in ["a1", "a2"] {
        let paused = s.switches(&AppId::from(app)).paused;
        expect(paused, || format!("{app} is not paused"))?;
    }
    wait(s.pause(false)).map_err(|e| format!("resume refused: {}", e.message))?;
    let paused = s.switches(&AppId::from("a1")).paused;
    expect(!paused, || "still paused after a resume".into())
}
