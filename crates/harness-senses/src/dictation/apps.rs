// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The app lists dictation follows, as the screen keeps them
//! (`screen::lists`): never copied, only asked.

use crate::screen::lists::{listed, CODE_APPS, EXCLUDED_BY_DEFAULT, PROTECTED_APPS};

/// Whether typed text can run in the app: a terminal, an editor, a
/// script runner. Its style is `literal`, and a line break is refused.
pub fn is_code_app(id: &str) -> bool {
    listed(CODE_APPS, id)
}

/// Whether the app takes no dictated text: a security prompt, the login
/// window, the system's settings, a password manager, and every app the
/// screen never reads.
pub fn is_protected(id: &str) -> bool {
    listed(PROTECTED_APPS, id) || listed(EXCLUDED_BY_DEFAULT, id)
}
