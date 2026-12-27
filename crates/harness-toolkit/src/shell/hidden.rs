// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hidden characters in a command or a path: the rules are
//! [`harness_core::safe`]'s; this module adds the refusal text.

pub use harness_core::safe::{first_hidden, is_hidden};

/// The refusal text for a `field` that holds `c` at character `at`.
pub fn refusal(field: &str, at: usize, c: char) -> String {
    format!(
        "The {field} holds U+{:04X} at character {at}, a character that is not shown or that changes how it is shown, so the person could not see what runs. Leave it out, or write it as an escape the command reads, such as printf '\\033'.",
        c as u32
    )
}
