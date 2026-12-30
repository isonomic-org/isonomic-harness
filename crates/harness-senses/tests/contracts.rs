// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted sink passes its contract suite, and a sink that breaks a
//! promise fails. The listener's are in `listener.rs`.

mod fails;
use fails::failure;
use harness_core::future::BoxFuture;
use harness_core::SessionId;
use harness_senses::dictate::Style;
use harness_senses::sink::{contract as typing, Target};
use harness_senses::*;

#[test]
fn the_fakes_pass() {
    typing::run(&typing::Scripted);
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
    fn move_away(&self, sink: &Follows, _to: typing::Move) {
        sink.0.go_to(Target::Field(Style::Sentences));
    }
    fn typed(&self, sink: &Follows) -> String {
        sink.0.text()
    }
    fn sent(&self, _sink: &Follows) -> bool {
        false
    }
}

#[test]
fn a_sink_that_follows_the_focus_fails() {
    let why = failure(|| typing::run(&FollowsBench));
    assert!(why.starts_with("text_goes_nowhere_else"), "{why}");
}
