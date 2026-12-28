// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A reply saved while it streams: every `PARTIAL_SAVE_MS` by the
//! session's clock, what the live channel showed since the last save is
//! written as an `assistant.partial`. The step's `assistant` or `attempt` replaces the
//! saves; a restart that finds them alone seals the reply from them as
//! `interrupted`, so what was written is kept.

use crate::machine::{Phase, Session};
use crate::*;

impl Session {
    /// Save what the streaming reply added, once the last save is
    /// `PARTIAL_SAVE_MS` old.
    pub(crate) fn save_partial(&mut self) {
        let now = self.now;
        let Some(Phase::Model(step)) = self.turn.as_mut().map(|t| &mut t.phase) else {
            return;
        };
        let due = now.saturating_sub(step.saved.0) >= PARTIAL_SAVE_MS;
        if step.purpose != Purpose::Reply || !due {
            return;
        }
        // Only what the live channel showed: a call written as text, or
        // a reply that may yet be one, is never saved as reply text.
        let shown = step.live.shown();
        let content = unsaved_reply(shown, step.saved.1);
        if content.is_empty() {
            return;
        }
        step.saved = (now, reply_mark(shown));
        let id = step.id.clone();
        self.emit(
            Some(id),
            Event::AssistantPartial(AssistantPartial { content }),
        );
    }

    /// The reply a restart keeps for the open `step`: its saves since its
    /// last `assistant` or `attempt`, sealed as `interrupted`, with a
    /// stream chunk per save. `None` when nothing was saved.
    pub(crate) fn saved_reply(&self, step: &StepId) -> Option<Assistant> {
        let (mut content, mut stream, mut started) = (Vec::new(), Vec::new(), 0);
        let own = self.events.iter().filter(|e| e.step.as_ref() == Some(step));
        for e in own {
            match &e.event {
                Event::StepStart(_) => started = e.at,
                Event::Assistant(_) | Event::Attempt(_) => (content, stream) = (vec![], vec![]),
                Event::AssistantPartial(p) => {
                    let at = e.at.saturating_sub(started) as u32;
                    let before = reply_mark(&content);
                    extend_reply(&mut content, &p.content);
                    // Each block the save touched gets the bytes it added.
                    let from = before.0.saturating_sub(1);
                    for (i, b) in content.iter().enumerate().skip(from) {
                        let had = if i + 1 == before.0 { before.1 } else { 0 };
                        let bytes = match b {
                            Block::Text { text } | Block::Reasoning { text, .. } => text.len(),
                            _ => 0,
                        };
                        if bytes > had {
                            stream.push(Chunk(i as u32, (bytes - had) as u32, at));
                        }
                    }
                }
                _ => {}
            }
        }
        (!content.is_empty()).then_some(Assistant {
            content,
            stop: StopReason::Interrupted,
            stream,
            usage: None,
            continues: None,
        })
    }
}
