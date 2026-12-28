// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! File jobs: at most four wait, a cancel ends one within a second, and
//! one waits behind a live capture. `forget` drops a session's jobs.

use super::super::{FileAsk, FileText};
use super::*;
use crate::SenseResult;
use harness_core::senses::errors;
use harness_core::CallId;

fn ask(path: &str, call: &str) -> FileAsk {
    FileAsk {
        session: SessionId::from("ses_a"),
        call: CallId::new(call),
        path: path.into(),
        start_s: 0,
        limit_s: 300,
    }
}

fn pending<T>(f: &mut BoxFuture<'_, T>) -> bool {
    let mut cx = Context::from_waker(Waker::noop());
    f.as_mut().poll(&mut cx).is_pending()
}

/// A dropped job answers within a second, with an error.
fn dropped_job<B: Bench>(b: &B, l: &B::Listener, job: &mut BoxFuture<'_, SenseResult<FileText>>) {
    let (got, _) = drive(b, l, job, 1_000).expect("a dropped job ends within a second");
    assert!(got.is_err(), "a dropped job gives no text");
}

pub(super) fn busy<B: Bench>(b: &B, l: &B::Listener) {
    let path = b.file(l, true);
    let asks: Vec<FileAsk> = (1..=5).map(|n| ask(&path, &format!("call_{n}"))).collect();
    let mut jobs: Vec<_> = asks.iter().map(|a| l.transcribe_file(a)).collect();
    for job in &mut jobs[..4] {
        assert!(pending(job), "a long job answered at once");
    }
    let fifth = drive(b, l, &mut jobs[4], 1_000).expect("a fifth job is refused at once");
    let code = fifth.0.err().map(|e| e.code);
    assert_eq!(code, Some(errors::SPEECH_BUSY));
    for a in &asks[..4] {
        b.wait(l.cancel_file(&a.session, &a.call));
    }
    for job in &mut jobs[..4] {
        dropped_job(b, l, job);
    }
}

pub(super) fn cancel<B: Bench>(b: &B, l: &B::Listener) {
    let path = b.file(l, true);
    let a = ask(&path, "call_1");
    let mut job = l.transcribe_file(&a);
    assert!(pending(&mut job), "a long job answered at once");
    b.wait(l.cancel_file(&a.session, &a.call));
    dropped_job(b, l, &mut job);
    // `forget` drops a session's jobs the same way.
    let a = ask(&path, "call_2");
    let mut job = l.transcribe_file(&a);
    assert!(pending(&mut job), "a long job answered at once");
    b.wait(l.forget(std::slice::from_ref(&a.session)));
    dropped_job(b, l, &mut job);
}

pub(super) fn behind<B: Bench>(b: &B, l: &B::Listener) {
    let path = b.file(l, false);
    let mut stream = start(b, l);
    let a = ask(&path, "call_1");
    let mut job = l.transcribe_file(&a);
    assert!(pending(&mut job), "a file job ran beside a live capture");
    b.pass(l, 1_000);
    assert!(pending(&mut job), "a file job ran beside a live capture");
    stop_all(b, l, &mut stream);
    let (got, _) = drive(b, l, &mut job, 30_000).expect("the job runs once the capture ended");
    got.unwrap_or_else(|e| panic!("the file is read: {e}"));
}
