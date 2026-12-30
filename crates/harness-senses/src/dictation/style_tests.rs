// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// T-DIC-24-1
#[test]
fn style_for_table_and_override() {
    let terminal = "com.apple.Terminal";
    let overrides = [(terminal.to_owned(), Style::Sentences)];
    assert_eq!(style_for(terminal, &[]), Style::Literal);
    assert_eq!(style_for(terminal, &overrides), Style::Sentences);
    assert_eq!(style_for("com.apple.MobileSMS", &[]), Style::Chat);
    assert_eq!(style_for("com.apple.mail", &[]), Style::Mail);
    assert_eq!(style_for("com.example.unknown", &[]), Style::Sentences);
    let chat = [("com.example.chat".to_owned(), Style::Chat)];
    assert_eq!(style_for("COM.EXAMPLE.CHAT", &chat), Style::Chat);
}

#[test]
fn deliverable_keeps_line_feeds_outside_literal() {
    assert_eq!(
        deliverable("a\r\nb\rc\td\u{7}", &Style::Sentences),
        "a\nb\ncd"
    );
    assert_eq!(
        deliverable("a\nb\u{2028}c\u{200b}", &Style::Literal),
        "a b c"
    );
}
