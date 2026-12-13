// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session store that follows a fault plan.

use harness_core::contract::wait;
use harness_core::*;
use harness_log::faults::{store_fault, FaultyStore};
use harness_log::*;

fn user(session: &SessionId, seq: Seq, text: &str) -> SessionEvent {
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

fn status(session: &SessionId, seq: Seq) -> SessionEvent {
    SessionEvent {
        event: Event::SessionStatus(SessionStatus {
            status: Status::Active,
            reason: None,
            calls: Vec::new(),
            deadline: None,
        }),
        ..user(session, seq, "")
    }
}

// T-EVL-10-4
#[test]
fn fail_n_wrapper_counts() {
    let store = FaultyStore::new(MemoryStore::new());
    store.plan.fail_n("append", 2);
    let s = SessionId::from("ses_1");
    let batch = [user(&s, 1, "hi")];
    let got: Vec<_> = (0..3).map(|_| wait(store.append(&s, &batch))).collect();
    assert_eq!(got, [Err(store_fault()), Err(store_fault()), Ok(())]);
    assert_eq!(store.plan.hits("append"), 2);
    assert_eq!(store.plan.calls("append"), 3);
    assert_eq!(store_fault(), StoreError::Backend("fault plan".into()));
    // Only the third append reached the store.
    assert_eq!(store.inner.events(&s), batch);
}

#[test]
fn faults_narrowed_to_an_event_type_meet_only_batches_holding_it() {
    let mut store = FaultyStore::new(MemoryStore::new());
    store.only = Some("session.status");
    store.plan.always_fail("append");
    let s = SessionId::from("ses_1");
    assert_eq!(wait(store.append(&s, &[user(&s, 1, "hi")])), Ok(()));
    let mixed = [user(&s, 2, "again"), status(&s, 3)];
    assert_eq!(wait(store.append(&s, &mixed)), Err(store_fault()));
    assert_eq!(store.plan.calls("append"), 2);
    assert_eq!(store.plan.hits("append"), 1);
    store.plan.clear();
    assert_eq!(wait(store.append(&s, &mixed)), Ok(()));
    assert_eq!(store.plan.hits("append"), 1);
}

#[test]
fn an_unreadable_session_and_the_other_operations_follow_the_plan() {
    let store = FaultyStore::new(MemoryStore::new());
    let (a, b) = (SessionId::from("ses_a"), SessionId::from("ses_b"));
    wait(store.append(&a, &[user(&a, 1, "a")])).unwrap();
    wait(store.append(&b, &[user(&b, 1, "b")])).unwrap();
    *store.unreadable.lock().unwrap() = Some(a.clone());
    assert_eq!(wait(store.read(&a, 0, 10)), Err(store_fault()));
    assert_eq!(wait(store.read(&b, 0, 10)).unwrap().len(), 1);
    store.plan.fail_n("read", 1);
    assert_eq!(wait(store.read(&b, 0, 10)), Err(store_fault()));
    assert_eq!(wait(store.read(&b, 0, 10)).unwrap().len(), 1);
    store.plan.fail_n("purge", 1);
    assert_eq!(
        wait(store.purge(std::slice::from_ref(&b))),
        Err(store_fault())
    );
    assert_eq!(wait(store.purge(&[b])), Ok(1));
    store.plan.fail_n("list_meta", 1);
    assert_eq!(wait(store.list_meta(None, None, 10)), Err(store_fault()));
    assert_eq!(wait(store.list_meta(None, None, 10)), Ok(Vec::new()));
}

#[test]
fn a_planned_panic_names_the_operation() {
    let store = FaultyStore::new(MemoryStore::new());
    store.plan.panic_once("read");
    let s = SessionId::from("ses_1");
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = wait(store.read(&s, 0, 1));
    }));
    let text = caught.unwrap_err();
    assert_eq!(text.downcast_ref::<String>().unwrap(), "fault plan: read");
    assert_eq!(wait(store.read(&s, 0, 1)), Err(StoreError::NotFound));
}
