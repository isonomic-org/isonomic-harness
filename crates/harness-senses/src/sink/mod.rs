// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text put where the person is typing: the [`TextSink`] an engine
//! implements over the operating system.

pub mod contract;
mod scripted;

pub use harness_core::capture::InsertMethod;
pub use scripted::{ScriptedSink, Target};

use crate::dictate::Style;
use crate::SenseResult;
use harness_core::future::BoxFuture;
use harness_core::SessionId;

/// An app on the person's computer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AppRef {
    /// Its identifier on the operating system.
    pub id: String,
    /// Its name, for the person.
    pub name: String,
}

/// Where typed text would go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    /// The app in front.
    pub app: AppRef,
    /// The field, if one takes text and the system names it.
    pub field: Option<String>,
    /// The field hides what is typed (a password).
    pub secure: bool,
    /// How this app's text is written. An app that runs commands is
    /// [`Style::Literal`].
    pub style: Style,
    /// The sink's name for this app and field, good until focus moves.
    pub id: String,
}

/// Text was put there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inserted {
    /// The app that has it.
    pub app: AppRef,
    /// How.
    pub method: InsertMethod,
    /// How many characters.
    pub chars: usize,
}

/// Puts text at the person's cursor, in whatever app is in front.
///
/// [`contract`] is the suite every implementation passes.
pub trait TextSink: Send + Sync {
    /// Where text would go now. It answers for a password field and a
    /// protected app too; `insert` refuses those.
    fn focus(&self) -> BoxFuture<'_, SenseResult<Focus>>;

    /// Put `text` at the cursor, whole, and nothing else: never Return or
    /// another key. Only if the focus is still `at` (`typing.moved`).
    /// Refused, with nothing typed: a secure field (`typing.secure_field`),
    /// a protected app (`typing.protected_app`), no field that takes text
    /// (`typing.no_field`), and a line break for an app that runs commands
    /// (`typing.line_break`).
    fn insert<'a>(
        &'a self,
        session: &'a SessionId,
        text: &'a str,
        at: &'a Focus,
    ) -> BoxFuture<'a, SenseResult<Inserted>>;
}
