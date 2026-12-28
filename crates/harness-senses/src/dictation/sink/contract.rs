// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sink contract: what every [`TextSink`] must do. The scripted sink
//! passes it here; an engine runs the same suite over the helper and real
//! fields.

mod paste;

use super::{ClipboardWrite, Focus, InsertMethod, Inserted, Posted, ScriptedSink};
use super::{SinkResult, Stroke, TextSink};
use crate::dictation::deliverable;
use harness_core::capture::{AppRef, Style};
use harness_core::contract::{check_tally, drive, Tally};
use harness_core::future::BoxFuture;
use harness_core::senses::errors;
use harness_core::SessionId;

/// What the suite needs beside the sink.
pub trait Bench {
    /// The sink under test.
    type Sink: TextSink;
    /// A fresh sink: an empty text field of `com.example.editor`, focus
    /// id `f1`, every permission given, an empty clipboard that reports
    /// reads, and a target that reads a paste 40 ms after the chord.
    fn sink(&self) -> Self::Sink;
    /// Set the focused field: `|` is the cursor, `[..]` a selection.
    fn set_field(&self, sink: &Self::Sink, text: &str);
    /// The focused field, marked the same way.
    fn field_text(&self, sink: &Self::Sink) -> String;
    /// Set the person's clipboard.
    fn set_clipboard(&self, sink: &Self::Sink, text: Option<&str>);
    /// What the clipboard holds.
    fn clipboard_text(&self, sink: &Self::Sink) -> Option<String>;
    /// Every clipboard write, by kind.
    fn clipboard_log(&self, sink: &Self::Sink) -> Vec<ClipboardWrite>;
    /// The person goes to `to` now.
    fn move_focus(&self, sink: &Self::Sink, to: Focus);
    /// The person goes to `to` after `chars` more typed characters.
    fn move_focus_after(&self, sink: &Self::Sink, chars: usize, to: Focus);
    /// The next inserts start with `method`.
    fn force(&self, sink: &Self::Sink, method: InsertMethod);
    /// Typing goes one character at a time.
    fn paced(&self, sink: &Self::Sink);
    /// The target reads a pasted entry this long after the chord.
    fn reads_at(&self, sink: &Self::Sink, ms: &[u64]);
    /// Someone else writes the clipboard `ms` after a paste published.
    fn external_write(&self, sink: &Self::Sink, ms: u64, text: &str);
    /// Inserts wait while held.
    fn hold(&self, sink: &Self::Sink, on: bool);
    /// Every key event the sink posted.
    fn key_log(&self, sink: &Self::Sink) -> Vec<Posted>;
    /// Run a future of the sink to its end.
    fn wait<T>(&self, f: BoxFuture<'_, T>) -> T {
        harness_core::contract::wait(f)
    }
}

/// The scripted sink's bench.
pub struct Scripted;

impl Bench for Scripted {
    type Sink = ScriptedSink;

    fn sink(&self) -> ScriptedSink {
        ScriptedSink::new()
    }
    fn set_field(&self, sink: &ScriptedSink, text: &str) {
        sink.field(text);
    }
    fn field_text(&self, sink: &ScriptedSink) -> String {
        sink.field_text()
    }
    fn set_clipboard(&self, sink: &ScriptedSink, text: Option<&str>) {
        sink.clipboard(text);
    }
    fn clipboard_text(&self, sink: &ScriptedSink) -> Option<String> {
        sink.clipboard_text()
    }
    fn clipboard_log(&self, sink: &ScriptedSink) -> Vec<ClipboardWrite> {
        sink.clipboard_log()
    }
    fn move_focus(&self, sink: &ScriptedSink, to: Focus) {
        sink.set_focus(to);
    }
    fn move_focus_after(&self, sink: &ScriptedSink, chars: usize, to: Focus) {
        sink.move_focus_after(chars, to);
    }
    fn force(&self, sink: &ScriptedSink, method: InsertMethod) {
        sink.force(method);
    }
    fn paced(&self, sink: &ScriptedSink) {
        sink.paced(true);
    }
    fn reads_at(&self, sink: &ScriptedSink, ms: &[u64]) {
        sink.reads_at(ms);
    }
    fn external_write(&self, sink: &ScriptedSink, ms: u64, text: &str) {
        sink.external_write(ms, text);
    }
    fn hold(&self, sink: &ScriptedSink, on: bool) {
        sink.hold(on);
    }
    fn key_log(&self, sink: &ScriptedSink) -> Vec<Posted> {
        sink.keys()
    }
}

/// How many cases the suite has.
pub const CASES: usize = 16;

/// Run the suite; panics at the first case that fails.
pub fn run(bench: &impl Bench) {
    if let Err(why) = check_tally(&tally(bench), CASES, &[]) {
        panic!("{why}");
    }
}

/// Run every case and count them.
pub fn tally<B: Bench>(bench: &B) -> Tally {
    let mut t = Tally::new();
    t.case("insert_refuses_moved_focus", || moved(bench));
    t.case("each_method_inserts_once", || each_method(bench));
    t.case("unconfirmed_is_reported_and_final", || {
        paste::unconfirmed(bench)
    });
    t.case("secure_field_refused_and_untouched", || secure(bench));
    t.case("protected_app_refused", || protected(bench));
    t.case("no_field_refused", || no_field(bench));
    t.case("clipboard_restored_only_if_still_ours", || {
        paste::ours(bench)
    });
    t.case("empty_clipboard_is_cleared_not_restored", || {
        paste::empty(bench)
    });
    t.case("two_pastes_keep_the_first_snapshot", || paste::two(bench));
    t.case("element_and_keys_never_touch_the_clipboard", || {
        paste::untouched(bench)
    });
    t.case("paced_typing_stops_when_focus_moves", || paced(bench));
    t.case("line_break_refused_in_code_app", || code_break(bench));
    t.case("no_bare_return_is_ever_sent", || no_return(bench));
    t.case("copy_is_an_ordinary_entry", || copy(bench));
    t.case("fifth_waiting_insert_is_busy", || busy(bench));
    t.case("forget_drops_queued_inserts", || forget(bench));
    t
}

const METHODS: [InsertMethod; 3] = [
    InsertMethod::Element,
    InsertMethod::Paste,
    InsertMethod::Keys,
];

fn session(name: &str) -> SessionId {
    SessionId::new(name)
}

/// A focus on `app` with field id `id`.
fn at(app: &str, id: &str) -> Focus {
    Focus {
        app: AppRef {
            id: app.into(),
            name: app.into(),
        },
        field: Some("text field".into()),
        secure: false,
        protected: false,
        id: id.into(),
        before: None,
        after: None,
        selection: false,
    }
}

fn focus<B: Bench>(b: &B, sink: &B::Sink) -> Focus {
    b.wait(sink.focus())
        .unwrap_or_else(|e| panic!("the focus reads: {}", e.code))
}

fn insert<B: Bench>(b: &B, sink: &B::Sink, text: &str) -> SinkResult<Inserted> {
    let f = focus(b, sink);
    b.wait(sink.insert(&session("s1"), text, &f))
}

fn code(r: SinkResult<Inserted>) -> &'static str {
    match r {
        Ok(i) => panic!("inserted with {:?}", i.method),
        Err(e) => e.code,
    }
}

/// The field holds `text` and nothing was posted, written or typed.
fn untouched<B: Bench>(b: &B, sink: &B::Sink, field: &str, what: &str) {
    assert_eq!(b.field_text(sink), field, "{what}: the field is unchanged");
    assert!(b.key_log(sink).is_empty(), "{what}: no key was posted");
    assert!(
        b.clipboard_log(sink).is_empty(),
        "{what}: the clipboard is untouched"
    );
}

fn moved<B: Bench>(b: &B) {
    let sink = b.sink();
    b.set_field(&sink, "ab|cd");
    let f1 = focus(b, &sink);
    b.move_focus(&sink, at("com.example.notes", "f2"));
    let r = b.wait(sink.insert(&session("s1"), "hello", &f1));
    let field = b.field_text(&sink);
    assert!(
        r.as_ref().err().map(|e| e.code) == Some(errors::TYPING_MOVED) && field == "ab|cd",
        "typed after the focus moved: {field:?}"
    );
}

fn each_method<B: Bench>(b: &B) {
    for m in METHODS {
        let sink = b.sink();
        b.set_field(&sink, "ab|cd");
        b.force(&sink, m.clone());
        let done = insert(b, &sink, "XY").unwrap_or_else(|e| panic!("{m:?}: {}", e.code));
        assert_eq!(done.method, m);
        assert_eq!(done.chars, 2, "{m:?}");
        assert_eq!(b.field_text(&sink), "abXY|cd", "{m:?}: once, at the cursor");
    }
}

fn refused<B: Bench>(b: &B, to: Focus, want: &str) {
    let sink = b.sink();
    b.set_field(&sink, "pw|");
    b.set_clipboard(&sink, Some("OLD"));
    b.move_focus(&sink, to);
    assert_eq!(code(insert(b, &sink, "hello")), want);
    untouched(b, &sink, "pw|", want);
    assert_eq!(b.clipboard_text(&sink).as_deref(), Some("OLD"));
}

fn secure<B: Bench>(b: &B) {
    let f = Focus {
        secure: true,
        ..at("com.example.editor", "f1")
    };
    refused(b, f, errors::TYPING_SECURE_FIELD);
}

fn protected<B: Bench>(b: &B) {
    let f = Focus {
        protected: true,
        ..at("com.example.editor", "f1")
    };
    refused(b, f, errors::TYPING_PROTECTED_APP);
}

fn no_field<B: Bench>(b: &B) {
    let f = Focus {
        field: None,
        ..at("com.example.editor", "f1")
    };
    refused(b, f, errors::TYPING_NO_FIELD);
}

fn paced<B: Bench>(b: &B) {
    let sink = b.sink();
    b.force(&sink, InsertMethod::Keys);
    b.paced(&sink);
    b.move_focus_after(&sink, 120, at("com.example.notes", "f2"));
    let e = insert(b, &sink, &"x".repeat(400)).expect_err("the focus moved");
    assert_eq!(e.code, errors::TYPING_MOVED);
    assert_eq!(e.chars, 120);
    assert_eq!(b.field_text(&sink), format!("{}|", "x".repeat(120)));
}

/// A code app the shared list knows.
const CODE_APP: &str = "com.apple.Terminal";

fn code_break<B: Bench>(b: &B) {
    let sink = b.sink();
    b.move_focus(&sink, at(CODE_APP, "f1"));
    assert_eq!(
        code(insert(b, &sink, "ls -la\n")),
        errors::TYPING_LINE_BREAK
    );
    untouched(b, &sink, "|", "a code app");
}

fn no_return<B: Bench>(b: &B) {
    for m in METHODS {
        for text in ["send it", "press enter\n", "ls -la\n"] {
            for style in [Style::Sentences, Style::Literal] {
                let sink = b.sink();
                b.force(&sink, m.clone());
                let literal = style == Style::Literal;
                if literal {
                    b.move_focus(&sink, at(CODE_APP, "f1"));
                }
                let r = insert(b, &sink, &deliverable(text, &style));
                let keys = b.key_log(&sink);
                assert!(!keys.contains(&Posted::Return), "bare return sent: {m:?}");
                if literal {
                    r.unwrap_or_else(|e| panic!("{m:?} literal: {}", e.code));
                    assert!(!b.field_text(&sink).contains('\n'), "{m:?}: a line break");
                } else if text.contains('\n') && m == InsertMethod::Keys {
                    assert!(keys.contains(&Posted::Stroke(Stroke::LineBreak)));
                }
            }
        }
    }
}

fn copy<B: Bench>(b: &B) {
    let sink = b.sink();
    b.wait(sink.copy(&session("s1"), "hello"))
        .unwrap_or_else(|e| panic!("copy: {}", e.code));
    assert_eq!(b.clipboard_text(&sink).as_deref(), Some("hello"));
    assert_eq!(b.clipboard_log(&sink), [ClipboardWrite::Copy]);
    assert!(b.key_log(&sink).is_empty(), "a copy posts no key");
}

type Pending<'a> = BoxFuture<'a, SinkResult<Inserted>>;

/// Poll once: the answer, if it came at once.
fn poll(f: &mut Pending<'_>) -> Option<SinkResult<Inserted>> {
    drive(f, 0, 1, |_| {}).map(|(r, _)| r)
}

fn busy<B: Bench>(b: &B) {
    let sink = b.sink();
    let f = focus(b, &sink);
    let s = session("s1");
    let texts = ["1", "2", "3", "4", "5", "6"];
    b.hold(&sink, true);
    let mut queued: Vec<Pending<'_>> = texts.iter().map(|t| sink.insert(&s, t, &f)).collect();
    for f in &mut queued[..5] {
        assert!(poll(f).is_none(), "one runs and four wait");
    }
    let sixth = poll(&mut queued[5]).expect("the fifth waiting insert answers at once");
    assert_eq!(code(sixth), errors::TYPING_BUSY);
    b.hold(&sink, false);
    for f in queued.drain(..5) {
        b.wait(f)
            .unwrap_or_else(|e| panic!("a waiting insert: {}", e.code));
    }
    assert_eq!(b.field_text(&sink), "12345|", "in order");
}

fn forget<B: Bench>(b: &B) {
    let sink = b.sink();
    let f = focus(b, &sink);
    let (one, two) = (session("s1"), session("s2"));
    b.hold(&sink, true);
    let mut a = sink.insert(&one, "A", &f);
    let mut gone = sink.insert(&two, "B", &f);
    let mut c = sink.insert(&one, "C", &f);
    for f in [&mut a, &mut gone, &mut c] {
        assert!(poll(f).is_none(), "held");
    }
    b.wait(sink.forget(std::slice::from_ref(&two)));
    b.hold(&sink, false);
    b.wait(a)
        .unwrap_or_else(|e| panic!("the running insert: {}", e.code));
    assert!(b.wait(gone).is_err(), "a forgotten insert types nothing");
    b.wait(c)
        .unwrap_or_else(|e| panic!("another session's insert: {}", e.code));
    assert_eq!(b.field_text(&sink), "AC|");
}
