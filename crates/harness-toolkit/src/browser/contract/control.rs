// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The surface rows on the person's control: secret fields, a held
//! browser, a takeover while a call runs, and a stopped call.

use super::{code_of, open, s, target, wait, Bench, HOME};
use crate::browser::{Action, Doc};
use crate::suite::Row;
use harness_core::future::BoxFuture;
use harness_core::kits::browser_errors as code;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

pub(super) fn rows<B: Bench + 'static>() -> Vec<Row<B>> {
    vec![
        ("typing_into_a_secret_field_is_refused", secret::<B>),
        (
            "reads_and_actions_are_refused_while_the_person_holds_the_browser",
            held::<B>,
        ),
        ("takeover_during_a_call_voids_its_result", takeover::<B>),
        ("stop_ends_a_running_page_call", stop::<B>),
    ]
}

fn poll<T>(f: &mut BoxFuture<'_, T>) -> Poll<T> {
    f.as_mut().poll(&mut Context::from_waker(Waker::noop()))
}

const HELD: &str = "The person is using the browser. Wait for them to hand it back.";

// T-WEB-22-1
fn secret<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    b.serve_doc(HOME, Doc::new("Sign in").field("Email").secret("Password"));
    let view = open(&**b, HOME);
    let refused = target(&**b, "s1", &view, "Password", Action::Type).expect_err("a secret");
    assert_eq!(refused.code, code::SECRET_FIELD);
    assert_eq!(
        refused.message,
        "This field takes a secret. Ask the person to fill it: they can take over the page."
    );
    None
}

// T-WEB-22-2
fn held<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    b.serve_doc(HOME, Doc::new("Shop").button("Go", None));
    let view = open(&**b, HOME);
    let one = s("s1");
    wait(b.hold(&one, &view.page)).expect("the person takes over");
    assert_eq!(b.held(&one).as_deref(), Some(view.page.as_str()));
    let read = wait(b.read(&one, &view.page)).expect_err("held");
    let aim = wait(b.target(&one, &view.page, Some("e1"), Action::Click)).expect_err("held");
    let opened = wait(b.open(&one, HOME, None)).expect_err("held");
    for e in [read, aim, opened] {
        assert_eq!((e.code, e.message.as_str()), (code::PERSON_CONTROL, HELD));
    }
    assert_eq!(b.pages(&one).len(), 1);
    let released = wait(b.release(&one)).expect("a hold to end");
    assert_eq!(released.page, view.page);
    wait(b.read(&one, &view.page)).expect("free again");
    None
}

// T-WEB-22-3
fn takeover<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    b.serve_doc(HOME, Doc::new("Shop").button("Pay", None).slow(2_000));
    let view = open(&**b, HOME);
    let at = target(&**b, "s1", &view, "Pay", Action::Click).expect("a button");
    b.hold_clock();
    let mut running = b.act(&at, Action::Click, "");
    assert!(poll(&mut running).is_pending());
    b.advance(1_000);
    wait(b.hold(&s("s1"), &view.page)).expect("the person takes over");
    b.advance(1_000);
    match poll(&mut running) {
        Poll::Ready(Err(e)) => assert_eq!(e.code, code::PERSON_CONTROL),
        other => panic!("the call must end refused, not {other:?}"),
    }
    None
}

// T-WEB-25-3
fn stop<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    b.serve_doc(HOME, Doc::new("Shop").heading("Shop"));
    let slow = "https://slow.example/";
    b.serve_doc(slow, Doc::new("Slow").loads_in(20_000));
    let view = open(&**b, HOME);
    b.hold_clock();
    let start = b.now();
    let one = s("s1");
    let mut running = b.open(&one, slow, Some(&view.page));
    assert!(poll(&mut running).is_pending());
    b.advance(2_000);
    drop(running);
    assert!(b.now() - start <= 2_100);
    assert_eq!(b.pages(&s("s1")).len(), 1);
    let kept = wait(b.read(&s("s1"), &view.page)).expect("the page stays");
    assert_eq!(kept.address, HOME);
    assert_eq!(code_of(wait(b.read(&s("s1"), "p9"))), code::UNKNOWN_PAGE);
    None
}
