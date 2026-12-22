// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract suites' bounded wait against futures that take real time:
//! one another thread finishes and wakes, one that is never woken and is
//! polled again until it is ready, and one that never ends.

use harness_core::contract::{wait, with_wait_limit};
use harness_core::future::BoxFuture;
use std::panic::catch_unwind;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

/// A future that another thread finishes after `delay`, and wakes.
fn finished_by_a_thread(delay: Duration) -> BoxFuture<'static, u32> {
    let shared: Arc<Mutex<(bool, Option<Waker>)>> = Arc::default();
    let theirs = shared.clone();
    thread::spawn(move || {
        thread::sleep(delay);
        let mut s = theirs.lock().unwrap();
        s.0 = true;
        if let Some(w) = s.1.take() {
            w.wake();
        }
    });
    Box::pin(std::future::poll_fn(move |cx| {
        let mut s = shared.lock().unwrap();
        if s.0 {
            Poll::Ready(42)
        } else {
            s.1 = Some(cx.waker().clone());
            Poll::Pending
        }
    }))
}

#[test]
fn a_future_another_thread_finishes_after_a_delay_is_waited_for() {
    let start = Instant::now();
    assert_eq!(wait(finished_by_a_thread(Duration::from_millis(300))), 42);
    assert!(start.elapsed() >= Duration::from_millis(300));
}

#[test]
fn a_woken_wait_returns_when_woken_and_not_at_the_bound() {
    let start = Instant::now();
    let got = with_wait_limit(Duration::from_secs(5), || {
        wait(finished_by_a_thread(Duration::from_millis(100)))
    });
    assert_eq!(got, 42);
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_future_that_is_never_woken_is_polled_again_until_ready() {
    let until = Instant::now() + Duration::from_millis(100);
    let polls = Arc::new(Mutex::new(0_u32));
    let counted = polls.clone();
    wait(Box::pin(std::future::poll_fn(move |_| {
        *counted.lock().unwrap() += 1;
        if Instant::now() >= until {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })));
    assert!(Instant::now() >= until);
    assert!(*polls.lock().unwrap() > 1);
}

#[test]
fn a_future_that_never_ends_fails_after_at_least_the_bound() {
    let start = Instant::now();
    let caught = with_wait_limit(Duration::from_millis(50), || {
        catch_unwind(|| wait::<()>(Box::pin(std::future::pending())))
    });
    let payload = caught.unwrap_err();
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"did not finish"));
    assert!(start.elapsed() >= Duration::from_millis(50));
}
