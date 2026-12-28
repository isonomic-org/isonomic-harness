// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The 120 English words that carry no content, left out when the guard
//! counts how many of a dictation's words a rewrite kept.

pub(super) const STOP_WORDS: &str = "\
    a about above after again against all also am an and any are as at be because been \
    before below between both but by can could did do does down during each few for from \
    had has have he her here him his how i if in into is it its just me more most my no \
    not now of off on once only or other our out over own same she should so some such \
    than that the their them then there these they this those through to too under until \
    up very was we were what when where which while who why will with would you your um \
    uh okay oh well yes let get got go us";

/// Whether `word` (lower case) is one of them.
pub(super) fn is_stop(word: &str) -> bool {
    STOP_WORDS.split_whitespace().any(|w| w == word)
}
