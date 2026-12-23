// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Why a sense could not do what was asked.

use harness_core::ErrorInfo;

/// A sense could not do what was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenseError {
    /// One of [`harness_core::senses::errors`].
    pub code: &'static str,
    /// What happened, for a person. Never what was heard or typed.
    pub message: String,
}

impl SenseError {
    /// An error with this code and message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        SenseError {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SenseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for SenseError {}

impl From<SenseError> for ErrorInfo {
    fn from(e: SenseError) -> Self {
        ErrorInfo::new(e.code, e.message)
    }
}

/// What a sense answers.
pub type SenseResult<T> = Result<T, SenseError>;
