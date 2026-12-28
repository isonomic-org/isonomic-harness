// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dictated text as words and line feeds, for the rules that work word by
//! word. Spaces and tabs only separate words; a line feed is kept.

/// A word with its marks, or a line feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Tok {
    Word(String),
    Feed,
}

impl Tok {
    pub(super) fn word(&self) -> Option<&str> {
        match self {
            Tok::Word(w) => Some(w),
            Tok::Feed => None,
        }
    }
}

/// `text` as words and line feeds; `\r\n` and `\r` are line feeds.
pub(super) fn split(text: &str) -> Vec<Tok> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push(Tok::Feed);
        }
        out.extend(line.split_whitespace().map(|w| Tok::Word(w.to_owned())));
    }
    out
}

/// Words joined by one space; no space beside a line feed.
pub(super) fn render(toks: &[Tok]) -> String {
    let mut out = String::new();
    for (i, t) in toks.iter().enumerate() {
        match t {
            Tok::Feed => out.push('\n'),
            Tok::Word(w) => {
                if i > 0 && toks[i - 1] != Tok::Feed {
                    out.push(' ');
                }
                out.push_str(w);
            }
        }
    }
    out
}

/// The first letter of `word` in upper case.
pub(super) fn capitalise(word: &str) -> String {
    let Some((i, c)) = word.char_indices().find(|(_, c)| c.is_alphabetic()) else {
        return word.to_owned();
    };
    let mut out = word[..i].to_owned();
    out.extend(c.to_uppercase());
    out.push_str(&word[i + c.len_utf8()..]);
    out
}

/// The first letter of `word` in lower case.
pub(super) fn lower_first(word: &str) -> String {
    let Some((i, c)) = word.char_indices().find(|(_, c)| c.is_alphabetic()) else {
        return word.to_owned();
    };
    let mut out = word[..i].to_owned();
    out.extend(c.to_lowercase());
    out.push_str(&word[i + c.len_utf8()..]);
    out
}

/// A mask token `{{n}}`.
pub(super) fn is_token(word: &str) -> bool {
    let core = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '{' && c != '}');
    core.strip_prefix("{{")
        .and_then(|r| r.strip_suffix("}}"))
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Marks that end a sentence.
pub(super) fn ends_sentence(word: &str) -> bool {
    let w = word.trim_end_matches(['"', '\'', ')', ']', '}', '\u{201d}', '\u{2019}', '»']);
    w.ends_with(['.', '!', '?', '…', '。', '！', '？'])
}
