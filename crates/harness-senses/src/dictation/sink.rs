// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text put where the person is typing, in any app: the [`TextSink`] an
//! engine implements over the helper, the pure rules it follows (the
//! method ladder, the refusals, the paste wait, the key strokes), a fake
//! and the contract suite.

pub mod contract;
mod fake;
mod ladder;
mod paste;
mod strokes;

pub use fake::{ClipboardWrite, Posted, ScriptedSink};
pub use harness_core::capture::{AppRef, ClipboardEnd, InsertMethod};
pub use ladder::{ladder, refusal_order, Attempt, LadderEnd, RefusalFacts, Seed, SinkMemory};
pub use paste::{paste_wait, PasteState, PasteStep};
pub use strokes::{key_strokes, Stroke};

use harness_core::future::BoxFuture;
use harness_core::SessionId;

/// A sink could not do what was asked. `code` is a constant of
/// `harness_core::senses::errors`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SinkError {
    /// The code.
    pub code: &'static str,
    /// One plain sentence; never the text, the clipboard or field content.
    pub message: String,
    /// Characters that reached the field before the failure (paced typing).
    pub chars: usize,
    /// The method that was running, if one was.
    pub method: Option<InsertMethod>,
}

impl SinkError {
    /// A refusal before any method ran.
    pub fn new(code: &'static str, message: &str) -> Self {
        SinkError {
            code,
            message: message.to_owned(),
            chars: 0,
            method: None,
        }
    }
}

/// The result of a sink call.
pub type SinkResult<T> = Result<T, SinkError>;

/// Where text would go now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    /// The app in front.
    pub app: AppRef,
    /// The focused field's role, such as `text field`; `None`: nothing
    /// takes text.
    pub field: Option<String>,
    /// The field is secure, or its process holds secure keyboard entry.
    pub secure: bool,
    /// The app is on the protected list.
    pub protected: bool,
    /// The sink's name for this app and field; good until the focus moves.
    pub id: String,
    /// The character before the cursor, when readable. Never logged.
    pub before: Option<char>,
    /// The character after the cursor (after the selection), when
    /// readable. Never logged.
    pub after: Option<char>,
    /// Text is selected and would be replaced.
    pub selection: bool,
}

/// What an insertion did.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Inserted {
    /// The app that received it.
    pub app: AppRef,
    /// The method that carried it.
    pub method: InsertMethod,
    /// Characters inserted.
    pub chars: usize,
    /// False: the request went out and the app did not confirm.
    pub confirmed: bool,
    /// For `Paste`: what became of the clipboard.
    pub clipboard: Option<ClipboardEnd>,
}

impl Inserted {
    /// What an insertion did; for an engine's sink.
    pub fn new(app: AppRef, method: InsertMethod, chars: usize, confirmed: bool) -> Self {
        Inserted {
            app,
            method,
            chars,
            confirmed,
            clipboard: None,
        }
    }

    /// The same, with what became of the clipboard.
    pub fn with_clipboard(self, clipboard: ClipboardEnd) -> Self {
        Inserted {
            clipboard: Some(clipboard),
            ..self
        }
    }
}

/// Types text into the focused field of any app. The engine implements
/// it over the helper; [`ScriptedSink`] is the fake, and [`contract`] the
/// suite every implementation passes.
pub trait TextSink: Send + Sync {
    /// Where text would go now. `typing.no_field` when nothing is focused;
    /// `senses.not_permitted` when the focus cannot be read.
    fn focus(&self) -> BoxFuture<'_, SinkResult<Focus>>;

    /// Put `text` at the cursor only if the focus is still `at` (same app
    /// id and same `id`), else `typing.moved`. Refuses, in the order of
    /// [`refusal_order`], before any method runs, and a line break in a
    /// code app (`typing.line_break`). Sends no key but the paste chord,
    /// text key events and Shift+Return for a line feed outside code apps:
    /// never a bare Return. At most one insert runs at a time; up to 4
    /// wait in order, a fifth is `typing.busy`.
    fn insert<'a>(
        &'a self,
        session: &'a SessionId,
        text: &'a str,
        at: &'a Focus,
    ) -> BoxFuture<'a, SinkResult<Inserted>>;

    /// Put `text` on the clipboard as an ordinary entry.
    fn copy<'a>(&'a self, session: &'a SessionId, text: &'a str) -> BoxFuture<'a, SinkResult<()>>;

    /// These sessions ended: drop queued inserts for them.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()>;
}
