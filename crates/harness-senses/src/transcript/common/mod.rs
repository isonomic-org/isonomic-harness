// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The everyday English words the vocabulary never replaces.

mod first;
mod second;

use std::collections::HashSet;
use std::sync::OnceLock;

/// The most common English words with their usual forms, in alphabetical
/// order, separated by spaces, in two parts.
pub const COMMON: [&str; 2] = [first::WORDS, second::WORDS];

/// Is `word` (lower case, straight apostrophe) an everyday English word?
pub(super) fn is_common(word: &str) -> bool {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| COMMON.iter().flat_map(|p| p.split_whitespace()).collect())
        .contains(word)
}
