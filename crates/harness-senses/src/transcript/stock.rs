// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What recognisers write on silence or music, and how little speech a
//! real phrase needs before it is believed (rule AUD-17.4). English.

/// Always dropped: caption artefacts and bracketed sounds. An entry that
/// ends in `by` also drops a text that starts with it.
pub const STOCK_ALWAYS: &[&str] = &[
    "thanks for watching",
    "thank you for watching",
    "thank you so much for watching",
    "please subscribe",
    "subscribe to my channel",
    "like and subscribe",
    "don't forget to subscribe",
    "see you in the next video",
    "[music]",
    "(music)",
    "music",
    "[applause]",
    "(applause)",
    "[laughter]",
    "(laughter)",
    "[silence]",
    "(silence)",
    "[blank_audio]",
    "[no audio]",
    "[inaudible]",
    "(inaudible)",
    "[noise]",
    "subtitles by",
    "captions by",
];

/// Dropped with under [`SHORT_SPEECH_MS`] of detected speech: real
/// phrases a recogniser also invents.
pub const STOCK_SHORT: &[&str] = &[
    "thank you",
    "thanks",
    "you",
    "bye",
    "bye bye",
    "okay",
    "ok",
    "the end",
    "yeah",
    "yes",
    "so",
    "hmm",
];

/// A phrase of [`STOCK_SHORT`] is believed from this much speech.
pub const SHORT_SPEECH_MS: u32 = 300;

/// Lower case, without the marks at its end.
fn plain(text: &str) -> String {
    let t = text.trim().to_lowercase().replace('\u{2019}', "'");
    t.trim_end_matches(['.', '!', '?', ',', '…', ' '])
        .to_owned()
}

/// Whether `text` is always dropped.
pub(super) fn always(text: &str) -> bool {
    let t = plain(text);
    STOCK_ALWAYS
        .iter()
        .any(|s| t == *s || (s.ends_with(" by") && t.starts_with(s)))
}

/// Whether `text` is dropped with `speech_ms` of speech; 0 is not known.
pub(super) fn short(text: &str, speech_ms: u32) -> bool {
    (1..SHORT_SPEECH_MS).contains(&speech_ms) && STOCK_SHORT.contains(&plain(text).as_str())
}
