// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sink contract: what every [`TextSink`] must do. The scripted sink
//! passes it here; an engine runs the same suite over real windows.

use super::{ScriptedSink, Target, TextSink};
use crate::dictate::Style;
use harness_core::contract::{check_tally, Tally};
use harness_core::future::BoxFuture;
use harness_core::senses::errors;
use harness_core::SessionId;

/// What the suite needs beside the sink.
pub trait Bench {
    /// The sink under test.
    type Sink: TextSink;

    /// A fresh sink with an empty `target` in front.
    fn sink(&self, target: Target) -> Self::Sink;

    /// Bring another field to the front.
    fn move_away(&self, sink: &Self::Sink);

    /// All the text that reached any app.
    fn typed(&self, sink: &Self::Sink) -> String;

    /// Run a future of the sink to its end.
    fn wait<T>(&self, f: BoxFuture<'_, T>) -> T {
        harness_core::contract::wait(f)
    }
}

/// The scripted sink's bench.
pub struct Scripted;

impl Bench for Scripted {
    type Sink = ScriptedSink;

    fn sink(&self, target: Target) -> ScriptedSink {
        ScriptedSink::new(target)
    }

    fn move_away(&self, sink: &ScriptedSink) {
        sink.go_to(Target::Field(Style::Sentences));
    }

    fn typed(&self, sink: &ScriptedSink) -> String {
        sink.text()
    }
}

/// How many cases the suite has.
pub const CASES: usize = 7;

/// Run the suite; panics at the first case that fails.
pub fn run(bench: &impl Bench) {
    if let Err(why) = check_tally(&tally(bench), CASES, &[]) {
        panic!("{why}");
    }
}

/// Run every case and count them.
pub fn tally(bench: &impl Bench) -> Tally {
    let mut t = Tally::new();
    t.case("text_arrives_exactly", || exactly(bench));
    t.case("text_goes_nowhere_else", || moved(bench));
    t.case("a_password_field_refuses", || {
        refused(bench, Target::Secure, "x", errors::TYPING_SECURE_FIELD);
    });
    t.case("a_protected_app_refuses", || {
        refused(bench, Target::Protected, "x", errors::TYPING_PROTECTED_APP);
    });
    t.case("no_field_refuses", || {
        refused(bench, Target::Nothing, "x", errors::TYPING_NO_FIELD);
    });
    t.case("an_app_that_runs_commands_takes_one_line", || {
        let code = Target::Field(Style::Literal);
        for text in ["a\nb", "a\n", "a\rb"] {
            refused(bench, code, text, errors::TYPING_LINE_BREAK);
        }
    });
    t.case("a_password_field_is_seen", || {
        for (target, secure) in [(Target::Secure, true), (Target::Field(Style::Chat), false)] {
            let sink = bench.sink(target);
            let focus = bench.wait(sink.focus()).expect("the focus is known");
            assert_eq!(focus.secure, secure);
        }
    });
    t
}

fn session() -> SessionId {
    SessionId::from("ses_a")
}

fn exactly(b: &impl Bench) {
    let sink = b.sink(Target::Field(Style::Sentences));
    let texts = ["Hi Maya. ", "One\ntwo é 👩‍👩‍👧 שלום. "];
    for text in texts {
        let at = b.wait(sink.focus()).expect("the focus is known");
        let done = b
            .wait(sink.insert(&session(), text, &at))
            .unwrap_or_else(|e| panic!("a text field must take text: {e}"));
        assert_eq!(done.chars, text.chars().count(), "the count is the text's");
        assert_eq!(done.app, at.app);
    }
    assert_eq!(b.typed(&sink), texts.concat());
}

fn moved(b: &impl Bench) {
    let sink = b.sink(Target::Field(Style::Sentences));
    let at = b.wait(sink.focus()).expect("the focus is known");
    b.move_away(&sink);
    let got = b.wait(sink.insert(&session(), "secret", &at));
    assert_eq!(got.map_err(|e| e.code), Err(errors::TYPING_MOVED));
    assert_eq!(b.typed(&sink), "", "nothing is typed anywhere");
}

fn refused(b: &impl Bench, target: Target, text: &str, code: &str) {
    let sink = b.sink(target);
    // A sink may refuse as early as the focus.
    let got = match b.wait(sink.focus()) {
        Ok(at) => b.wait(sink.insert(&session(), text, &at)).map(|_| ()),
        Err(e) => Err(e),
    };
    assert_eq!(got.map_err(|e| e.code), Err(code));
    assert_eq!(b.typed(&sink), "", "nothing is typed on a refusal");
}
