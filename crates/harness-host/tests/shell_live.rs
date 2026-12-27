// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Live output of commands for the person's view: bounded, sent only to
//! who may see the session, and never part of the log.

mod shell_bench;
use harness_core::shell::{LIVE_EVERY_MS, LIVE_MAX};
use harness_core::*;
use harness_host::*;
use harness_toolkit::shell::live::Limiter;
use shell_bench::*;
use std::task::{Context, Poll, Waker};

/// The live output a subscription holds now.
fn outputs(sub: &mut Subscription) -> Vec<LiveOutput> {
    let mut cx = Context::from_waker(Waker::noop());
    let mut got = Vec::new();
    loop {
        let mut next = sub.next_update();
        match next.as_mut().poll(&mut cx) {
            Poll::Ready(Some(Update::Output(o))) => got.push(o),
            Poll::Ready(Some(_)) => {}
            Poll::Ready(None) | Poll::Pending => return got,
        }
    }
}

fn say_x(b: &Bench, s: &SessionId) {
    let sink = b.exec.sink().expect("the host watches the backend");
    sink.output(s, &CallId::from("cal_0009"), None, "x");
}

// T-SHL-24-1
#[test]
fn live_output_is_rate_limited_and_bounded() {
    let chunk: String = (0..10_486)
        .map(|i| char::from(b'a' + (i % 26) as u8))
        .collect();
    let mut limiter = Limiter::new();
    let mut sent = Vec::new();
    let mut all = String::new();
    for i in 0..100u64 {
        all.push_str(&chunk);
        sent.extend(limiter.push(i * 10, &chunk));
    }
    sent.extend(limiter.drain());
    assert!(
        sent.len() <= 1_000 / LIVE_EVERY_MS as usize + 1,
        "{}",
        sent.len()
    );
    assert!(sent.iter().all(|(t, _)| t.len() <= LIVE_MAX));
    assert!(
        sent.iter().skip(1).all(|(_, skipped)| *skipped),
        "the view fell behind"
    );
    let last = &sent.last().unwrap().0;
    assert!(all.ends_with(last.as_str()));
}

// T-SHL-24-3
#[test]
fn live_output_goes_only_to_the_owner_and_the_shell() {
    let b = bench();
    let s1 = b.create(&b.a);
    let s2 = b.create(&b.b);
    let mut a = b.m.block_on(b.m.host.subscribe(&b.a, &s1, 0)).unwrap();
    let mut shell = b.m.block_on(b.m.host.subscribe(&b.shell, &s1, 0)).unwrap();
    let mut other = b.m.block_on(b.m.host.subscribe(&b.b, &s2, 0)).unwrap();
    assert_eq!(
        b.m.block_on(b.m.host.subscribe(&b.b, &s1, 0)).err(),
        Some(HostError::NotFound)
    );
    say_x(&b, &s1);
    for sub in [&mut a, &mut shell] {
        let got = outputs(sub);
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].session.clone(), got[0].text.as_str()),
            (s1.clone(), "x")
        );
        assert!(!got[0].skipped);
    }
    assert!(outputs(&mut other).is_empty());
}

// T-SHL-24-2
#[test]
fn the_log_is_the_same_with_and_without_a_watcher() {
    let logs: Vec<String> = [true, false]
        .into_iter()
        .map(|watched| {
            let b = bench();
            let s = b.create(&b.a);
            let sub = watched.then(|| b.m.block_on(b.m.host.subscribe(&b.a, &s, 0)).unwrap());
            b.run(&s, "make serve", "");
            say_x(&b, &s);
            b.m.advance(1_000);
            b.m.host.tick();
            b.m.run();
            b.calls(&s, "process_stop", "{\"process\":\"p1\"}");
            drop(sub);
            b.log_text(&s)
        })
        .collect();
    assert_eq!(logs[0], logs[1]);
    assert!(!logs[0].contains("\"x\""));
}
