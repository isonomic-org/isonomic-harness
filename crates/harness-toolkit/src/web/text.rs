// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a read's text means and how it is shown: the kind of a content
//! type, whether a page needs scripts, the lines a search in a page finds,
//! sizes in words, and the fixed sentences of the read results. Services
//! call [`content_kind`] and [`needs_scripts`] so every backend decides
//! alike. Pure functions.

use harness_tools::parts::parts;

/// What a content type means for a read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentKind {
    /// A document to read as marked text.
    Html,
    /// Text passed through.
    Text,
    /// Not read as text.
    NotText,
}

/// The kind of a content type header value: `text/html` and
/// `application/xhtml+xml` are HTML; `text/*`, `application/json`,
/// `application/xml` and types ending `+json` or `+xml` are text; a missing
/// or empty type and everything else is not text. Parameters and case are
/// ignored.
pub fn content_kind(content_type: &str) -> ContentKind {
    let t = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match t.as_str() {
        "text/html" | "application/xhtml+xml" => ContentKind::Html,
        "application/json" | "application/xml" => ContentKind::Text,
        t if t.starts_with("text/") && t.len() > 5 => ContentKind::Text,
        t if t.contains('/') && (t.ends_with("+json") || t.ends_with("+xml")) => ContentKind::Text,
        _ => ContentKind::NotText,
    }
}

/// What the service measured on fetched HTML.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Signals {
    /// Bytes of readable text.
    pub text_bytes: usize,
    /// Bytes inside script elements.
    pub script_bytes: usize,
    /// An element with id `root`, `app`, `__next`, `__nuxt` or `svelte`
    /// holding under 80 bytes of text.
    pub empty_root: bool,
    /// A script element with a source address.
    pub external_script: bool,
    /// A `noscript` element whose text asks for scripts to be enabled.
    pub noscript_warning: bool,
}

/// Whether the page shows its content only when scripts run.
pub fn needs_scripts(s: Signals) -> bool {
    (s.text_bytes < 250 && s.script_bytes > 30_000)
        || (s.empty_root && s.text_bytes < 800 && s.external_script)
        || (s.noscript_warning && s.text_bytes < 1_200)
}

/// The lines of `text` containing `find` without regard to case, each as
/// `N| line`, where N is the part the line starts in when `text` is cut
/// under `budget`.
pub fn find_lines(text: &str, find: &str, budget: usize) -> String {
    let wanted = find.to_lowercase();
    let mut out = String::new();
    let mut at = 0;
    let starts: Vec<usize> = parts(text, budget.max(1))
        .iter()
        .map(|p| {
            let s = at;
            at += p.len();
            s
        })
        .collect();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let part = starts.partition_point(|s| *s <= offset).max(1);
        let bare = line.trim_end_matches(['\n', '\r']);
        if bare.to_lowercase().contains(&wanted) {
            out.push_str(&format!("{part}| {bare}\n"));
        }
        offset += line.len();
    }
    out
}

/// `999 bytes`, `1.2 KB`, `1.2 MB`: decimal units, one decimal from 1,000.
pub fn size_words(bytes: u64) -> String {
    let one = |n: u64, unit: u64| {
        let tenths = (n * 10 + unit / 2) / unit;
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    match bytes {
        0..=999 => format!("{bytes} bytes"),
        1_000..=999_999 => format!("{} KB", one(bytes, 1_000)),
        _ => format!("{} MB", one(bytes, 1_000_000)),
    }
}

/// The script hint when the session is offered `page_open`.
pub const NEEDS_SCRIPTS_OPEN: &str =
    "This page needs scripts to show its content. Open it with page_open.\n";
/// The script hint otherwise.
pub const NEEDS_SCRIPTS: &str =
    "This page needs scripts to show its content, which read_url does not run.\n";
/// After the address, for a body with no content type.
pub const NO_TYPE: &str = "has no content type, so it is not read as text.";
/// The last line of a page cut at the body limit.
pub const WAS_CUT: &str = "The page was cut at 5 MiB.\n";
/// The whole text of a page nested too deep to convert.
pub const UNSAFE_MARKUP: &str = "[The page could not be converted safely.]";
/// The body of a page with no readable text.
pub const NO_TEXT: &str = "The page has no readable text.\n";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_in_words() {
        assert_eq!(size_words(999), "999 bytes");
        assert_eq!(size_words(1_200), "1.2 KB");
        assert_eq!(size_words(1_200_000), "1.2 MB");
        assert_eq!(size_words(52_428_800), "52.4 MB");
    }

    #[test]
    fn scripts_are_needed_by_the_three_signals() {
        let shell = Signals {
            text_bytes: 7,
            empty_root: true,
            external_script: true,
            ..Signals::default()
        };
        assert!(needs_scripts(shell));
        let article = Signals {
            text_bytes: 5_000,
            script_bytes: 90_000,
            ..shell
        };
        assert!(!needs_scripts(article));
        let warned = Signals {
            text_bytes: 100,
            noscript_warning: true,
            ..Signals::default()
        };
        assert!(needs_scripts(warned));
    }
}
