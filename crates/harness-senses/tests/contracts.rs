// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fakes pass their contract suites, and a listener or sink that
//! breaks a promise fails.

use harness_core::contract::with_wait_limit;
use harness_core::future::{BoxFuture, BoxStream};
use harness_core::{CaptureId, SessionId};
use harness_senses::dictate::Style;
use harness_senses::listener::contract as listening;
use harness_senses::sink::{contract as typing, Target};
use harness_senses::*;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

#[test]
fn the_fakes_pass() {
    listening::run(&listening::Scripted);
    typing::run(&typing::Scripted);
}

/// The message a suite fails with.
fn failure(suite: impl FnOnce()) -> String {
    let run = || with_wait_limit(Duration::from_millis(50), suite);
    let payload = catch_unwind(AssertUnwindSafe(run)).expect_err("the suite must fail");
    *payload.downcast::<String>().expect("a text")
}

#[derive(Clone, Copy)]
enum Wrong {
    /// `stop` drops what is not transcribed.
    StopCancels,
    /// `cancel` still gives the rest.
    CancelDrains,
    /// `forget` does nothing.
    Remembers,
}

struct BadListener(ScriptedListener, Wrong);

impl Listener for BadListener {
    fn start(&self, spec: ListenSpec) -> BoxFuture<'_, SenseResult<BoxStream<'static, Heard>>> {
        self.0.start(spec)
    }
    fn stop<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, ()> {
        match self.1 {
            Wrong::StopCancels => self.0.cancel(s, c),
            _ => self.0.stop(s, c),
        }
    }
    fn cancel<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, ()> {
        match self.1 {
            Wrong::CancelDrains => self.0.stop(s, c),
            _ => self.0.cancel(s, c),
        }
    }
    fn roles(&self) -> Vec<(SpeechRole, bool)> {
        self.0.roles()
    }
    fn busy(&self) -> Option<(SessionId, CaptureId)> {
        self.0.busy()
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        match self.1 {
            Wrong::Remembers => Box::pin(async {}),
            _ => self.0.forget(sessions),
        }
    }
}

struct BadListeners(Wrong);

impl listening::Bench for BadListeners {
    type Listener = BadListener;
    fn listener(&self) -> BadListener {
        BadListener(listening::Bench::listener(&listening::Scripted), self.0)
    }
    fn finals(&self) -> usize {
        listening::Bench::finals(&listening::Scripted)
    }
}

#[test]
fn a_listener_that_breaks_a_promise_fails() {
    for (wrong, case) in [
        (Wrong::StopCancels, "stop_gives_all_that_was_said"),
        (Wrong::CancelDrains, "cancel_gives_nothing_more"),
        (Wrong::Remembers, "forget_ends_the_sessions_capture"),
    ] {
        let why = failure(|| listening::run(&BadListeners(wrong)));
        assert!(why.starts_with(case), "{why}");
    }
}

/// Types into whatever is in front now.
struct Follows(ScriptedSink);

impl TextSink for Follows {
    fn focus(&self) -> BoxFuture<'_, SenseResult<Focus>> {
        self.0.focus()
    }
    fn insert<'a>(
        &'a self,
        session: &'a SessionId,
        text: &'a str,
        _at: &'a Focus,
    ) -> BoxFuture<'a, SenseResult<Inserted>> {
        Box::pin(async move {
            let now = self.0.focus().await?;
            self.0.insert(session, text, &now).await
        })
    }
}

struct FollowsBench;

impl typing::Bench for FollowsBench {
    type Sink = Follows;
    fn sink(&self, target: Target) -> Follows {
        Follows(ScriptedSink::new(target))
    }
    fn move_away(&self, sink: &Follows) {
        sink.0.go_to(Target::Field(Style::Sentences));
    }
    fn typed(&self, sink: &Follows) -> String {
        sink.0.text()
    }
}

#[test]
fn a_sink_that_follows_the_focus_fails() {
    let why = failure(|| typing::run(&FollowsBench));
    assert!(why.starts_with("text_goes_nowhere_else"), "{why}");
}
