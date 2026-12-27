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

/// What of the log the request needs: whether the session frames, and
/// whether a turn was started by a capture.
pub(crate) fn marks(events: &[SessionEvent]) -> (bool, bool) {
    let mut framed = false;
    let mut captured = false;
    for e in events {
        match &e.event {
            Event::SessionStart(s) => framed = s.outside_frame,
            Event::TurnStart(t) => captured |= is_capture(&t.cause),
            _ => {}
        }
    }
    (framed, captured)
}

/// Whether a turn was started by a capture.
pub fn is_capture(cause: &Cause) -> bool {
    matches!(cause, Cause::Other(c) if c == "capture")
}

/// Tag the request with what its history holds. (Results are framed as
/// the history is built, `view::live`; the note is in the logged system
/// text.)
pub(crate) fn apply(req: &mut ModelRequest, captured: bool) {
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
    if captured {
        tags.push(PrivacyTag::ContainsTranscript);
    }
    for tag in [PrivacyTag::ContainsScreen, PrivacyTag::ContainsTranscript] {
        if tags.contains(&tag) && !req.privacy.contains(&tag) {
            req.privacy.push(tag);
        }
    }
}
