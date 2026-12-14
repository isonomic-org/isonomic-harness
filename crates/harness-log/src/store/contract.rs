// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session store contract: what every [`SessionStore`] must do.
//! [`MemoryStore`](super::MemoryStore) passes it here; the engine's store
//! runs the same suite over its database, through [`tally`] and
//! [`harness_core::contract::check_tally`].

use super::{SessionMeta, SessionStore, StoreError};
use harness_core::contract::{check_tally, wait, Tally};
use harness_core::*;

/// What the suite needs beyond the trait: nothing today.
pub trait Bench: SessionStore {}

impl<S: SessionStore> Bench for S {}

/// A case: its name and its check.
type Case<B> = (&'static str, fn(&B));

/// The number of cases [`tally`] runs.
pub const CASES: usize = 8;

/// Every case, each over a fresh store from `make`; panics on the first
/// failure, with its case's name first, and when a case did not run.
pub fn run<B: Bench>(make: impl Fn() -> B) {
    let t = tally(make);
    check_tally(&t, CASES, &[]).unwrap_or_else(|e| panic!("store contract: {e}"));
}

/// Every case, each over a fresh store from `make`, counted and named
/// after its function. Panics on the first failure, with the case's name
/// first.
pub fn tally<B: Bench>(make: impl Fn() -> B) -> Tally {
    let cases: [Case<B>; CASES] = [
        (
            "append_then_read_returns_the_events_in_order",
            append_then_read_returns_the_events_in_order,
        ),
        (
            "read_of_an_unknown_session_is_empty",
            read_of_an_unknown_session_is_empty,
        ),
        (
            "append_refuses_a_gap_in_sequence_numbers",
            append_refuses_a_gap_in_sequence_numbers,
        ),
        (
            "sessions_do_not_see_each_other",
            sessions_do_not_see_each_other,
        ),
        ("put_meta_replaces_the_row", put_meta_replaces_the_row),
        ("list_meta_filters_by_app", list_meta_filters_by_app),
        ("purge_removes_events_and_row", purge_removes_events_and_row),
        ("purge_reports_the_count", purge_reports_the_count),
    ];
    let mut t = Tally::new();
    for (name, case) in cases {
        t.case(name, || case(&make()));
    }
    t
}

fn id(name: &str) -> SessionId {
    SessionId::from(name)
}

/// A user message `text` at `seq` of `session`.
fn event(session: &SessionId, seq: Seq, text: &str) -> SessionEvent {
    SessionEvent {
        session: session.clone(),
        seq,
        at: 1_000 + seq,
        turn: None,
        step: None,
        event: Event::User(User {
            content: vec![Block::text(text)],
        }),
    }
}

/// Events `from..=to` of `session`.
fn events(session: &SessionId, from: Seq, to: Seq) -> Vec<SessionEvent> {
    (from..=to)
        .map(|n| event(session, n, &format!("message {n}")))
        .collect()
}

fn row(session: &SessionId, app: &str, title: Option<&str>) -> SessionMeta {
    SessionMeta {
        id: session.clone(),
        app: AppId::from(app),
        class: SessionClass::Interactive,
        preset: PresetRef {
            id: PresetId::from("chat"),
            version: 1,
        },
        title: title.map(str::to_owned),
        status: Status::Active,
        archived: false,
        forked_from: None,
        created_at: 1_000,
        updated_at: 1_000,
        model: None,
    }
}

fn append<B: Bench>(store: &B, session: &SessionId, batch: &[SessionEvent]) {
    wait(store.append(session, batch)).expect("the store takes the next events");
}

fn read<B: Bench>(store: &B, session: &SessionId) -> Vec<SessionEvent> {
    wait(store.read(session, 0, usize::MAX)).expect("the store reads a known session")
}

fn append_then_read_returns_the_events_in_order<B: Bench>(store: &B) {
    let s = id("ses_a");
    append(store, &s, &events(&s, 1, 3));
    append(store, &s, &events(&s, 4, 5));
    assert_eq!(read(store, &s), events(&s, 1, 5));
    // A page starts after the seq asked and holds at most the limit.
    let page = wait(store.read(&s, 2, 2)).expect("a page");
    assert_eq!(page, events(&s, 3, 4));
    assert_eq!(wait(store.read(&s, 5, 10)), Ok(Vec::new()));
}

fn read_of_an_unknown_session_is_empty<B: Bench>(store: &B) {
    // No events: an empty log, or a session the store says it lacks.
    match wait(store.read(&id("ses_none"), 0, 10)) {
        Ok(found) => assert!(found.is_empty(), "{found:?}"),
        Err(e) => assert_eq!(e, StoreError::NotFound),
    }
}

fn append_refuses_a_gap_in_sequence_numbers<B: Bench>(store: &B) {
    let s = id("ses_a");
    append(store, &s, &events(&s, 1, 2));
    let gap = wait(store.append(&s, &events(&s, 4, 4)));
    assert!(
        matches!(gap, Err(StoreError::Conflict { .. })),
        "a gap must be refused: {gap:?}"
    );
    let again = wait(store.append(&s, &events(&s, 2, 3)));
    assert!(
        matches!(again, Err(StoreError::Conflict { .. })),
        "an overwrite must be refused: {again:?}"
    );
    assert_eq!(
        read(store, &s),
        events(&s, 1, 2),
        "nothing of a refusal kept"
    );
}

fn sessions_do_not_see_each_other<B: Bench>(store: &B) {
    let (a, b) = (id("ses_a"), id("ses_b"));
    append(store, &a, &events(&a, 1, 2));
    append(store, &b, &events(&b, 1, 3));
    assert_eq!(read(store, &a), events(&a, 1, 2));
    assert_eq!(read(store, &b), events(&b, 1, 3));
}

fn put_meta_replaces_the_row<B: Bench>(store: &B) {
    let s = id("ses_a");
    wait(store.put_meta(&row(&s, "chat", None))).expect("a row is written");
    let titled = row(&s, "chat", Some("Plans"));
    wait(store.put_meta(&titled)).expect("a row is replaced");
    assert_eq!(wait(store.get_meta(&s)), Ok(Some(titled.clone())));
    let all = wait(store.list_meta(None, None, 10)).expect("rows");
    assert_eq!(all, [titled]);
    assert_eq!(wait(store.get_meta(&id("ses_none"))), Ok(None));
}

fn list_meta_filters_by_app<B: Bench>(store: &B) {
    let rows = [
        row(&id("ses_c"), "chat", None),
        row(&id("ses_a"), "chat", None),
        row(&id("ses_b"), "notes", None),
    ];
    for r in &rows {
        wait(store.put_meta(r)).expect("a row is written");
    }
    let ids = |rows: Vec<SessionMeta>| rows.into_iter().map(|m| m.id).collect::<Vec<_>>();
    let chat = AppId::from("chat");
    let mine = wait(store.list_meta(Some(&chat), None, 10)).expect("rows");
    assert_eq!(ids(mine), [id("ses_a"), id("ses_c")], "ascending by id");
    let all = wait(store.list_meta(None, None, 10)).expect("rows");
    assert_eq!(ids(all), [id("ses_a"), id("ses_b"), id("ses_c")]);
    let after = id("ses_a");
    let page = wait(store.list_meta(Some(&chat), Some(&after), 10)).expect("a page");
    assert_eq!(ids(page), [id("ses_c")]);
    let first = wait(store.list_meta(None, None, 1)).expect("a page");
    assert_eq!(ids(first), [id("ses_a")]);
}

fn purge_removes_events_and_row<B: Bench>(store: &B) {
    let (a, b) = (id("ses_a"), id("ses_b"));
    for s in [&a, &b] {
        append(store, s, &events(s, 1, 2));
        wait(store.put_meta(&row(s, "chat", None))).expect("a row is written");
    }
    wait(store.purge(std::slice::from_ref(&a))).expect("a purge");
    match wait(store.read(&a, 0, 10)) {
        Ok(left) => assert!(left.is_empty(), "{left:?}"),
        Err(e) => assert_eq!(e, StoreError::NotFound),
    }
    assert_eq!(wait(store.get_meta(&a)), Ok(None));
    assert_eq!(read(store, &b), events(&b, 1, 2), "another session stays");
    assert!(wait(store.get_meta(&b)).expect("a row").is_some());
}

fn purge_reports_the_count<B: Bench>(store: &B) {
    let (a, b) = (id("ses_a"), id("ses_b"));
    append(store, &a, &events(&a, 1, 3));
    append(store, &b, &events(&b, 1, 2));
    let gone = wait(store.purge(&[a.clone(), b.clone(), id("ses_none")]));
    assert_eq!(gone, Ok(5));
    assert_eq!(wait(store.purge(&[a])), Ok(0), "nothing is left to purge");
}
