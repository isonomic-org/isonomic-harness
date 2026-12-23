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

/// Where the person goes before the text arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// To another field of the same app.
    Field,
    /// To another app.
    App,
}

/// What the suite needs beside the sink.
pub trait Bench {
    /// The sink under test.
    type Sink: TextSink;

    /// A fresh sink with an empty `target` in front.
    fn sink(&self, target: Target) -> Self::Sink;

    /// Bring another text field to the front.
    fn move_away(&self, sink: &Self::Sink, to: Move);

    /// All the text that reached any app.
    fn typed(&self, sink: &Self::Sink) -> String;

    /// Whether any app was told to send or run something, as by Return.
    fn sent(&self, sink: &Self::Sink) -> bool;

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

    fn move_away(&self, sink: &ScriptedSink, _to: Move) {
        sink.go_to(Target::Field(Style::Sentences));
    }

    fn typed(&self, sink: &ScriptedSink) -> String {
        sink.text()
    }

    /// The scripted sink has no keys at all.
    fn sent(&self, _sink: &ScriptedSink) -> bool {
        false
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
        for text in ["a\nb", "a\n", "a\rb", "a\u{2028}b", "a\u{85}", "a\u{f}b"] {
            refused(bench, code, text, errors::TYPING_LINE_BREAK);
        }
    });
    t.case("the_focus_says_what_is_in_front", || seen(bench));
    t
}

fn session() -> SessionId {
    SessionId::from("ses_a")
}

fn seen(b: &impl Bench) {
    let targets = [
        Target::Field(Style::Sentences),
        Target::Field(Style::Chat),
        Target::Field(Style::Literal),
        Target::Secure,
        Target::Protected,
        Target::Nothing,
    ];
    for target in targets {
        let sink = b.sink(target);
        let focus = b
            .wait(sink.focus())
            .unwrap_or_else(|e| panic!("{target:?}: the focus is always known: {e}"));
        assert_eq!(focus.secure, target == Target::Secure, "{target:?}");
        if let Target::Field(style) = target {
            assert_eq!(focus.style, style);
        }
        if target == Target::Nothing {
            assert_eq!(focus.field, None, "nothing takes text");
        }
    }
}

fn exactly(b: &impl Bench) {
    exactly_in(b, Style::Sentences, &["Hi Maya. ", "One\ntwo é 👩‍👩‍👧 שלום. "]);
    exactly_in(b, Style::Chat, &["On my way\nSee you there", "\n"]);
    exactly_in(b, Style::Literal, &["git status"]);
}

fn exactly_in(b: &impl Bench, style: Style, texts: &[&str]) {
    let sink = b.sink(Target::Field(style));
    for text in texts {
        let at = b.wait(sink.focus()).expect("the focus is known");
        let done = b
            .wait(sink.insert(&session(), text, &at))
            .unwrap_or_else(|e| panic!("a text field must take text: {e}"));
        assert_eq!(done.chars, text.chars().count(), "the count is the text's");
        assert_eq!(done.app, at.app);
    }
    assert_eq!(b.typed(&sink), texts.concat());
    assert!(!b.sent(&sink), "typing never sends or runs anything");
}

fn moved(b: &impl Bench) {
    for to in [Move::Field, Move::App] {
        let sink = b.sink(Target::Field(Style::Sentences));
        let at = b.wait(sink.focus()).expect("the focus is known");
        b.move_away(&sink, to);
        let got = b.wait(sink.insert(&session(), "secret", &at));
        let got = got.map_err(|e| e.code);
        assert_eq!(got, Err(errors::TYPING_MOVED), "{to:?}");
        assert_eq!(b.typed(&sink), "", "nothing is typed anywhere");
    }
}

fn refused(b: &impl Bench, target: Target, text: &str, code: &str) {
    let sink = b.sink(target);
    let at = b.wait(sink.focus()).expect("the focus is known");
    let got = b.wait(sink.insert(&session(), text, &at));
    assert_eq!(got.map_err(|e| e.code), Err(code), "{text:?}");
    assert_eq!(b.typed(&sink), "", "nothing is typed on a refusal");
    assert!(!b.sent(&sink), "nothing is sent on a refusal");
}
