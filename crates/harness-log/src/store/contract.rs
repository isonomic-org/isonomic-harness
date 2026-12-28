// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session store contract: what every [`SessionStore`] must do.
//! [`MemoryStore`](super::MemoryStore) passes it here; the engine's store
//! runs the same suite over its database, through [`tally`] and
//! [`harness_core::contract::check_tally`]. [`failures`] runs every case
//! whatever fails, and [`run_case`] one case by its name. The search
//! cases hold an engine's text index to the rules of [`crate::search`].

mod search;

use super::{MemoryStore, SessionMeta, SessionStore, StoreError};
use harness_core::contract::{check_tally, wait, Tally};
use harness_core::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// What the suite needs beyond the trait: nothing today.
pub trait Bench: SessionStore {}

impl<S: SessionStore> Bench for S {}

/// A case: its name and its check.
type Case<B> = (&'static str, fn(&B));

/// The number of cases [`tally`] runs.
pub const CASES: usize = 27;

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
    let mut t = Tally::new();
    for (name, case) in cases::<B>() {
        t.case(name, || case(&make()));
    }
    t
}

/// The names of the cases, in run order.
pub fn names() -> [&'static str; CASES] {
    let names: Vec<&'static str> = cases::<MemoryStore>().iter().map(|(n, _)| *n).collect();
    names.try_into().expect("CASES counts every case")
}

/// Every case, each over a fresh store from `make`, run to the end
/// whatever fails: the cases that failed, in run order, each with what
/// was seen (`"<case>: <message>"`). Empty when the store passes.
pub fn failures<B: Bench>(make: impl Fn() -> B) -> Vec<(&'static str, String)> {
    let mut failed = Vec::new();
    for (name, case) in cases::<B>() {
        let mut t = Tally::new();
        let ran = catch_unwind(AssertUnwindSafe(|| t.case(name, || case(&make()))));
        if let Err(payload) = ran {
            failed.push((name, message(payload.as_ref())));
        }
    }
    failed
}

/// Run the case `name` over `store`. Panics, with the case's name first,
/// when it fails, and when the suite has no case of that name.
pub fn run_case<B: Bench>(name: &str, store: &B) {
    let Some((name, case)) = cases::<B>().into_iter().find(|(n, _)| *n == name) else {
        panic!("{name}: the store suite has no such case");
    };
    Tally::new().case(name, || case(store));
}

/// The text of a panic payload.
fn message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else {
        "panicked".to_owned()
    }
}

/// Every case with its name, in run order: the log cases, then the
/// search cases of [`search`].
fn cases<B: Bench>() -> Vec<Case<B>> {
    let mut all = log_cases::<B>().to_vec();
    all.extend(search::cases::<B>());
    all
}

fn log_cases<B: Bench>() -> [Case<B>; 13] {
    [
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
        (
            "seq_starts_at_one_and_is_dense",
            seq_starts_at_one_and_is_dense,
        ),
        (
            "gap_is_refused_and_nothing_is_written",
            gap_is_refused_and_nothing_is_written,
        ),
        (
            "repeat_of_stored_seq_is_refused",
            repeat_of_stored_seq_is_refused,
        ),
        ("batch_is_all_or_nothing", batch_is_all_or_nothing),
        (
            "read_from_seq_returns_the_tail",
            read_from_seq_returns_the_tail,
        ),
    ]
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
        parent: None,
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

/// The refusal of a batch at `found` where `expected` was next.
fn conflict(expected: Seq, found: Seq) -> Result<(), StoreError> {
    Err(StoreError::Conflict { expected, found })
}

/// The seqs a read of the whole session gives; none when the store says
/// it lacks the session.
fn seqs<B: Bench>(store: &B, session: &SessionId) -> Vec<Seq> {
    match wait(store.read(session, 0, usize::MAX)) {
        Ok(found) => found.iter().map(|e| e.seq).collect(),
        Err(StoreError::NotFound) => Vec::new(),
        Err(e) => panic!("a read failed: {e:?}"),
    }
}

fn seq_starts_at_one_and_is_dense<B: Bench>(store: &B) {
    let s = id("ses_a");
    let late = wait(store.append(&s, &events(&s, 2, 3)));
    assert_eq!(late, conflict(1, 2), "a log starts at seq 1");
    assert_eq!(
        seqs(store, &s),
        Vec::<Seq>::new(),
        "nothing of a refusal kept"
    );
    append(store, &s, &events(&s, 1, 3));
    append(store, &s, &events(&s, 4, 4));
    assert_eq!(seqs(store, &s), [1, 2, 3, 4]);
}

fn gap_is_refused_and_nothing_is_written<B: Bench>(store: &B) {
    let s = id("ses_a");
    append(store, &s, &events(&s, 1, 40));
    let gap = wait(store.append(&s, &events(&s, 42, 43)));
    assert_eq!(gap, conflict(41, 42), "a gap is refused, naming both seqs");
    assert_eq!(
        read(store, &s),
        events(&s, 1, 40),
        "nothing of a refusal kept"
    );
    append(store, &s, &events(&s, 41, 43));
    assert_eq!(read(store, &s), events(&s, 1, 43));
}

fn repeat_of_stored_seq_is_refused<B: Bench>(store: &B) {
    let s = id("ses_a");
    append(store, &s, &events(&s, 1, 3));
    let last = wait(store.append(&s, &[event(&s, 3, "again")]));
    assert_eq!(last, conflict(4, 3), "the last seq again");
    let first = wait(store.append(&s, &events(&s, 1, 2)));
    assert_eq!(first, conflict(4, 1), "the first seq again");
    assert_eq!(read(store, &s), events(&s, 1, 3), "nothing is overwritten");
}

fn batch_is_all_or_nothing<B: Bench>(store: &B) {
    let s = id("ses_a");
    append(store, &s, &events(&s, 1, 2));
    // The batch starts right and breaks inside: none of it is kept.
    let mut batch = events(&s, 3, 4);
    batch.push(event(&s, 6, "after a gap"));
    assert_eq!(wait(store.append(&s, &batch)), conflict(5, 6));
    assert_eq!(
        read(store, &s),
        events(&s, 1, 2),
        "no part of the batch kept"
    );
    append(store, &s, &events(&s, 3, 5));
    assert_eq!(read(store, &s), events(&s, 1, 5));
}

fn read_from_seq_returns_the_tail<B: Bench>(store: &B) {
    let s = id("ses_a");
    append(store, &s, &events(&s, 1, 10));
    let tail = |after, limit| wait(store.read(&s, after, limit)).expect("a read");
    assert_eq!(tail(6, usize::MAX), events(&s, 7, 10));
    assert_eq!(tail(9, usize::MAX), events(&s, 10, 10));
    assert_eq!(tail(0, 3), events(&s, 1, 3));
    assert_eq!(tail(10, usize::MAX), Vec::new(), "nothing after the last");
    assert_eq!(tail(20, 5), Vec::new(), "nothing past the end");
    assert_eq!(tail(4, 0), Vec::new(), "a limit of none reads none");
}
