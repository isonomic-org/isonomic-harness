// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Outside content in a request: whether the session frames it, and the
//! privacy tags the history earns, judged on the request as built after
//! compaction, so a trimmed result still counts. The log keeps the raw
//! text.

use crate::model::{ModelRequest, Part};
use harness_core::privacy::tag_for_tool;
use harness_core::*;
use std::collections::BTreeMap;

/// What the history holds that earns a tag on its own, outside any
/// result: a turn a capture started, a turn's context with the screen.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Held {
    captured: bool,
    screened: bool,
}

impl Held {
    /// Take one event into account.
    pub(crate) fn see(&mut self, event: &Event) {
        match event {
            Event::TurnStart(t) => self.captured |= is_capture(&t.cause),
            Event::System(s) => {
                let screen = s.context.as_ref().and_then(|c| c.screen.as_ref());
                self.screened |= s.origin == SystemOrigin::Context && screen.is_some();
            }
            _ => {}
        }
    }
}

/// What of the log the request needs: whether the session frames, and
/// what it holds outside results. Events before a compaction count.
pub(crate) fn marks(events: &[SessionEvent]) -> (bool, Held) {
    let mut framed = false;
    let mut held = Held::default();
    for e in events {
        if let Event::SessionStart(s) = &e.event {
            framed = s.outside_frame;
        }
        held.see(&e.event);
    }
    (framed, held)
}

/// Whether a turn was started by a capture.
pub fn is_capture(cause: &Cause) -> bool {
    matches!(cause, Cause::Capture) || matches!(cause, Cause::Other(c) if c == "capture")
}

/// Tag the request with what its history holds. (Results are framed as
/// the history is built, `view::live`; the note is in the logged system
/// text.)
pub(crate) fn apply(req: &mut ModelRequest, held: Held) {
    let tools: BTreeMap<CallId, String> = req
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(|p| match p {
            Part::ToolCall { call, tool, .. } => Some((call.clone(), tool.clone())),
            _ => None,
        })
        .collect();
    let mut tags = Vec::new();
    for m in &req.messages {
        for p in &m.content {
            if let Part::ToolResult { call, .. } = p {
                tags.extend(tools.get(call).and_then(|t| tag_for_tool(t)));
            }
        }
    }
    if held.captured {
        tags.push(PrivacyTag::ContainsTranscript);
    }
    if held.screened {
        tags.push(PrivacyTag::ContainsScreen);
    }
    for tag in [PrivacyTag::ContainsScreen, PrivacyTag::ContainsTranscript] {
        if tags.contains(&tag) && !req.privacy.contains(&tag) {
            req.privacy.push(tag);
        }
    }
}
