// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The card of a write to a running process: which process, how long it
//! has run, what it shows now, the text and the key, and the warnings.

use super::super::clean::clean;
use super::super::danger::warning_for_input;
use super::super::keys::Key;
use super::super::prompt::elapsed_words;
use super::super::Process;
use super::item;
use harness_core::access::PreviewItem;
use harness_core::shell::{CARD_BYTES, CARD_LINES};

/// The last [`CARD_LINES`] lines of cleaned output, at most
/// [`CARD_BYTES`], cut at the front at a character.
pub(super) fn tail_lines(raw: &str) -> String {
    let text = clean(raw);
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(CARD_LINES);
    let tail = lines[from..].join("\n");
    let mut at = tail.len().saturating_sub(CARD_BYTES);
    while !tail.is_char_boundary(at) {
        at += 1;
    }
    tail[at..].to_owned()
}

/// The items of the card, in order.
pub(super) fn write_card(
    p: &Process,
    now: u64,
    tail: &str,
    text: &str,
    key: Key,
) -> Vec<PreviewItem> {
    let mut items = vec![
        item("Process", format!("{}: {}", p.id, p.command)),
        item("Running for", elapsed_words(now.saturating_sub(p.started))),
    ];
    let waiting = if tail.is_empty() {
        "(no output yet)"
    } else {
        tail
    };
    let (shown, hidden) = PreviewItem::outside("Waiting on", waiting);
    items.push(shown);
    items.push(item(
        "Text",
        if text.is_empty() { "(nothing)" } else { text },
    ));
    items.push(item("Key", key.label()));
    items.push(item(
        "Note",
        "The process may have changed folder or state since its command was approved.",
    ));
    if let Some(w) = warning_for_input(&p.command, text) {
        items.push(item("Warning", w));
    }
    items.extend(hidden);
    items
}
