// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `assistant.partial` (revision 7): a reply saved while it streams, so a
//! crash keeps what was written.

use crate::block::Block;
use serde::{Deserialize, Serialize};

/// How often a streaming reply is saved, by the session's clock, in ms.
pub const PARTIAL_SAVE_MS: u64 = 3_000;

/// `assistant.partial`: what a reply step streamed since its last save.
/// The step's `assistant` or `attempt` replaces every partial before it;
/// one left without either is what a restart keeps
/// (`docs/schema-revisions.md`).
/// Never model history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssistantPartial {
    /// The blocks added since the last save. The first continues the last
    /// block saved when both are text or both reasoning
    /// ([`extend_reply`]).
    pub content: Vec<Block>,
}

/// Add `more` to `blocks` as streaming does: a text block continues a
/// text block before it, and reasoning continues reasoning.
pub fn extend_reply(blocks: &mut Vec<Block>, more: &[Block]) {
    for b in more {
        match (blocks.last_mut(), b) {
            (Some(Block::Text { text: t }), Block::Text { text }) => t.push_str(text),
            (Some(Block::Reasoning { text: t, .. }), Block::Reasoning { text, .. }) => {
                t.push_str(text)
            }
            _ => blocks.push(b.clone()),
        }
    }
}

/// What `blocks` holds past a save `mark`: the blocks saved and the bytes
/// of the last of them. Empty when nothing was added.
pub fn unsaved_reply(blocks: &[Block], mark: (usize, usize)) -> Vec<Block> {
    let (count, bytes) = mark;
    let mut out = Vec::new();
    if let Some(last) = count.checked_sub(1).and_then(|i| blocks.get(i)) {
        let rest = |t: &str| t.get(bytes..).unwrap_or_default().to_owned();
        match last {
            Block::Text { text } if text.len() > bytes => out.push(Block::text(rest(text))),
            Block::Reasoning { text, elapsed_ms } if text.len() > bytes => {
                out.push(Block::Reasoning {
                    text: rest(text),
                    elapsed_ms: *elapsed_ms,
                })
            }
            _ => {}
        }
    }
    out.extend(blocks.iter().skip(count).cloned());
    out
}

/// The save mark of `blocks`: how many there are and the bytes of the
/// last text or reasoning.
pub fn reply_mark(blocks: &[Block]) -> (usize, usize) {
    let bytes = match blocks.last() {
        Some(Block::Text { text }) | Some(Block::Reasoning { text, .. }) => text.len(),
        _ => 0,
    };
    (blocks.len(), bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reasoning(t: &str) -> Block {
        Block::Reasoning {
            text: t.into(),
            elapsed_ms: None,
        }
    }

    #[test]
    fn saves_in_pieces_rebuild_the_reply() {
        let mut live = vec![Block::text("1, 2")];
        let mut saved = Vec::new();
        let first = unsaved_reply(&live, (0, 0));
        extend_reply(&mut saved, &first);
        let at = reply_mark(&live);
        extend_reply(
            &mut live,
            &[Block::text(", 3"), reasoning("hm"), Block::text("4")],
        );
        let more = unsaved_reply(&live, at);
        assert_eq!(
            more,
            [Block::text(", 3"), reasoning("hm"), Block::text("4")]
        );
        extend_reply(&mut saved, &more);
        assert_eq!(saved, live);
        assert!(unsaved_reply(&live, reply_mark(&live)).is_empty());
    }
}
