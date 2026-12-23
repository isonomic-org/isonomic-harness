// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A sink over an app that a test describes.

use super::{AppRef, Focus, InsertMethod, Inserted, TextSink};
use crate::dictate::{ends_line, Style};
use crate::{SenseError, SenseResult};
use harness_core::future::{ready, BoxFuture};
use harness_core::senses::errors;
use harness_core::SessionId;
use std::sync::{Mutex, MutexGuard};

/// What is in front of the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A text field that takes text this way.
    Field(Style),
    /// A password field.
    Secure,
    /// An app that takes no typed text.
    Protected,
    /// An app with no text field.
    Nothing,
}

/// A sink for tests: one app in front, and the text it was given.
pub struct ScriptedSink(Mutex<Inner>);

struct Inner {
    target: Target,
    moves: u32,
    unavailable: bool,
    fail: Option<SenseError>,
    text: String,
}

impl ScriptedSink {
    /// A sink with this in front.
    pub fn new(target: Target) -> Self {
        ScriptedSink(Mutex::new(Inner {
            target,
            moves: 0,
            unavailable: false,
            fail: None,
            text: String::new(),
        }))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The person goes to another app or field.
    pub fn go_to(&self, target: Target) {
        let mut inner = self.inner();
        inner.target = target;
        inner.moves += 1;
    }

    /// Nothing answers any more, or it does again.
    pub fn set_unavailable(&self, unavailable: bool) {
        self.inner().unavailable = unavailable;
    }

    /// A text field answers with this error instead of taking text, or
    /// takes it again with `None`.
    pub fn fail(&self, error: Option<SenseError>) {
        self.inner().fail = error;
    }

    /// All the text typed so far.
    pub fn text(&self) -> String {
        self.inner().text.clone()
    }
}

impl Inner {
    fn focus(&self) -> SenseResult<Focus> {
        if self.unavailable {
            let why = "Typing is not available.";
            return Err(SenseError::new(errors::SENSES_UNAVAILABLE, why));
        }
        Ok(Focus {
            app: AppRef {
                id: "org.example.editor".into(),
                name: "Editor".into(),
            },
            field: (self.target != Target::Nothing).then(|| "body".into()),
            secure: self.target == Target::Secure,
            style: match self.target {
                Target::Field(style) => style,
                _ => Style::Sentences,
            },
            id: format!("focus-{}", self.moves),
        })
    }

    fn insert(&mut self, text: &str, at: &Focus) -> SenseResult<Inserted> {
        let now = self.focus()?;
        let refuse = |code, why: &str| Err(SenseError::new(code, why));
        if now.id != at.id {
            return refuse(errors::TYPING_MOVED, "Another window is in front.");
        }
        match self.target {
            Target::Secure => {
                return refuse(errors::TYPING_SECURE_FIELD, "This is a password field.")
            }
            Target::Protected => {
                return refuse(errors::TYPING_PROTECTED_APP, "This app takes no text.")
            }
            Target::Nothing => return refuse(errors::TYPING_NO_FIELD, "Nothing takes text here."),
            Target::Field(Style::Literal) if text.contains(ends_line) => {
                return refuse(errors::TYPING_LINE_BREAK, "The text has a line break.")
            }
            Target::Field(_) => {
                if let Some(e) = &self.fail {
                    return Err(e.clone());
                }
            }
        }
        self.text.push_str(text);
        Ok(Inserted {
            app: now.app,
            method: InsertMethod::Paste,
            chars: text.chars().count(),
        })
    }
}

impl TextSink for ScriptedSink {
    fn focus(&self) -> BoxFuture<'_, SenseResult<Focus>> {
        ready(self.inner().focus())
    }

    fn insert<'a>(
        &'a self,
        _session: &'a SessionId,
        text: &'a str,
        at: &'a Focus,
    ) -> BoxFuture<'a, SenseResult<Inserted>> {
        ready(self.inner().insert(text, at))
    }
}
