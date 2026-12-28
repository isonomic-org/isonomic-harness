// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sink contract over the scripted sink, and canaries: sinks that
//! break one rule each must fail the suite with its message.

use harness_core::contract::wait;
use harness_core::future::{ready, BoxFuture};
use harness_core::SessionId;
use harness_senses::dictation::sink::contract::{self, Bench, Scripted};
use harness_senses::dictation::sink::{
    ClipboardEnd, ClipboardWrite, Focus, InsertMethod, Inserted, Posted, ScriptedSink, SinkResult,
    TextSink,
};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

/// T-DIC-14-1, T-DIC-15-3, T-DIC-16-3, T-DIC-17-3, T-DIC-18-1, T-DIC-37-1
#[test]
fn scripted_sink_passes_the_contract() {
    contract::run(&Scripted);
}

/// A scripted sink with one rule broken.
struct Broken {
    sink: ScriptedSink,
    rule: Rule,
    returns: Mutex<usize>,
}

#[derive(Clone, Copy)]
enum Rule {
    /// Types wherever the focus is now.
    IgnoresMove,
    /// Puts the person's clipboard back over someone else's write.
    RestoresOverNewer,
    /// Ends text that has a line break with Return.
    SendsReturn,
}

impl TextSink for Broken {
    fn focus(&self) -> BoxFuture<'_, SinkResult<Focus>> {
        self.sink.focus()
    }

    fn insert<'a>(
        &'a self,
        session: &'a SessionId,
        text: &'a str,
        at: &'a Focus,
    ) -> BoxFuture<'a, SinkResult<Inserted>> {
        let result = match self.rule {
            Rule::IgnoresMove => {
                let now = wait(self.sink.focus()).expect("focus");
                wait(self.sink.insert(session, text, &now))
            }
            Rule::RestoresOverNewer => {
                let before = self.sink.clipboard_text();
                let r = wait(self.sink.insert(session, text, at));
                if matches!(&r, Ok(i) if i.clipboard == Some(ClipboardEnd::Changed)) {
                    self.sink.clipboard(before.as_deref());
                }
                r
            }
            Rule::SendsReturn => {
                let r = wait(self.sink.insert(session, text, at));
                if r.is_ok() && text.contains('\n') {
                    *self.returns.lock().unwrap() += 1;
                }
                r
            }
        };
        ready(result)
    }

    fn copy<'a>(&'a self, session: &'a SessionId, text: &'a str) -> BoxFuture<'a, SinkResult<()>> {
        self.sink.copy(session, text)
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.sink.forget(sessions)
    }
}

struct Canary(Rule);

impl Bench for Canary {
    type Sink = Broken;

    fn sink(&self) -> Broken {
        Broken {
            sink: ScriptedSink::new(),
            rule: self.0,
            returns: Mutex::new(0),
        }
    }
    fn set_field(&self, s: &Broken, text: &str) {
        Scripted.set_field(&s.sink, text);
    }
    fn field_text(&self, s: &Broken) -> String {
        Scripted.field_text(&s.sink)
    }
    fn set_clipboard(&self, s: &Broken, text: Option<&str>) {
        Scripted.set_clipboard(&s.sink, text);
    }
    fn clipboard_text(&self, s: &Broken) -> Option<String> {
        Scripted.clipboard_text(&s.sink)
    }
    fn clipboard_log(&self, s: &Broken) -> Vec<ClipboardWrite> {
        Scripted.clipboard_log(&s.sink)
    }
    fn move_focus(&self, s: &Broken, to: Focus) {
        Scripted.move_focus(&s.sink, to);
    }
    fn move_focus_after(&self, s: &Broken, chars: usize, to: Focus) {
        Scripted.move_focus_after(&s.sink, chars, to);
    }
    fn force(&self, s: &Broken, method: InsertMethod) {
        Scripted.force(&s.sink, method);
    }
    fn paced(&self, s: &Broken) {
        Scripted.paced(&s.sink);
    }
    fn reads_at(&self, s: &Broken, ms: &[u64]) {
        Scripted.reads_at(&s.sink, ms);
    }
    fn external_write(&self, s: &Broken, ms: u64, text: &str) {
        Scripted.external_write(&s.sink, ms, text);
    }
    fn hold(&self, s: &Broken, on: bool) {
        Scripted.hold(&s.sink, on);
    }
    fn key_log(&self, s: &Broken) -> Vec<Posted> {
        let mut keys = Scripted.key_log(&s.sink);
        keys.extend(std::iter::repeat_n(
            Posted::Return,
            *s.returns.lock().unwrap(),
        ));
        keys
    }
}

fn fails_with(rule: Rule, message: &str) {
    let failed = catch_unwind(AssertUnwindSafe(|| contract::run(&Canary(rule)))).unwrap_err();
    let text = failed.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(text.contains(message), "{text}");
}

#[test]
fn a_sink_that_types_after_a_move_fails() {
    fails_with(Rule::IgnoresMove, "typed after the focus moved");
}

#[test]
fn a_sink_that_restores_over_a_newer_clipboard_fails() {
    fails_with(Rule::RestoresOverNewer, "restored over a newer clipboard");
}

#[test]
fn a_sink_that_sends_return_fails() {
    fails_with(Rule::SendsReturn, "bare return sent");
}
