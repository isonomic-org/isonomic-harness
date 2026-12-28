// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which style an app gets (rule 7.24.1), and what may never be typed
//! (rule 7.24.5).

use super::apps::is_code_app;
use harness_core::capture::Style;

/// The built-in table: only the operating system's own mail and messages
/// apps. Every other app comes through the person's overrides; `literal`
/// comes from the code-app list.
pub const STYLES: &[(&str, Style)] = &[
    ("com.apple.mail", Style::Mail),
    ("com.apple.MobileSMS", Style::Chat),
];

/// The style for an app id: the person's override, else `literal` for a
/// code app, else the table, else `sentences`.
pub fn style_for(app_id: &str, overrides: &[(String, Style)]) -> Style {
    let same = |id: &str| id.eq_ignore_ascii_case(app_id);
    if let Some((_, s)) = overrides.iter().find(|(id, _)| same(id)) {
        return s.clone();
    }
    if is_code_app(app_id) {
        return Style::Literal;
    }
    let row = STYLES.iter().find(|(id, _)| same(id));
    row.map_or(Style::Sentences, |(_, s)| s.clone())
}

/// A line break or a control character that an app could take for the
/// end of a command.
pub(crate) fn breaks(c: char) -> bool {
    c < ' ' || matches!(c, '\u{7f}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Take out what may never be typed (rule 7.24.5). `literal`: every line
/// break and control character is one space, so the text is one line.
/// Otherwise `\r\n` and `\r` are line feeds, and every other such
/// character goes. In every style what does not show goes too.
pub fn deliverable(text: &str, style: &Style) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let literal = *style == Style::Literal;
    text.chars()
        .filter_map(|c| match c {
            c if breaks(c) && literal => Some(' '),
            '\n' => Some('\n'),
            c if breaks(c) => None,
            c => harness_core::text::shows(c).then_some(c),
        })
        .collect()
}

#[cfg(test)]
#[path = "style_tests.rs"]
mod tests;
