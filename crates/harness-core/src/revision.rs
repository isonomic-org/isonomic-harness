// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which schema revision an event needs.

use crate::event::{Event, SessionEvent};
use crate::kinds::ScopeKind;
use crate::payload::{Attempt, Compacted, StepStart, TurnEnd};
use crate::ApprovalRequest;
use crate::{ErrorInfo, SCHEMA_REVISION};

/// The lowest schema revision whose readers understand a value in full.
///
/// Every change that adds a schema item adds or extends an impl here, in
/// the same change as the item. A type with no later item is 1.
pub trait Revised {
    /// 1 for a value that revision-1 readers understand in full, else the
    /// revision that introduced the newest item the value holds.
    fn revision(&self) -> u32;
}

impl Revised for SessionEvent {
    fn revision(&self) -> u32 {
        self.event.revision()
    }
}

impl Revised for Event {
    fn revision(&self) -> u32 {
        match self {
            Event::Compacted(p) => p.revision(),
            Event::CaptureRedacted(_) => 15,
            Event::CaptureDelivered(d) if d.is_later() => 15,
            Event::CaptureEnd(e) if e.is_dictation() => 15,
            Event::CaptureGap(_) => 14,
            Event::CaptureStart(s) if s.is_later() => 14,
            Event::Transcript(t) if t.forced || t.speaker.is_some() => 14,
            Event::CaptureEnd(e) if e.is_later() => 14,
            Event::TurnStart(t)
                if t.capture.is_some() || t.fresh || t.cause == crate::Cause::Capture =>
            {
                14
            }
            Event::System(s) if s.context.as_ref().is_some_and(screened) => 13,
            Event::CaptureEnd(e) if e.glances.is_some() || e.paused_ms.is_some() => 13,
            Event::Attempt(p) => p.revision(),
            Event::TurnEnd(p) => p.revision(),
            Event::StepStart(p) => p.revision(),
            Event::ApprovalRequest(p) => p.revision(),
            Event::User(u) if u.content.iter().any(sized_picture) => 11,
            Event::SessionStart(p) if p.flags.is_some() || p.depth > 0 => 10,
            Event::SessionStart(p) if p.memory_off => 9,
            Event::SessionStatus(p) if p.mode.is_some() => 10,
            Event::System(s) if s.untrusted => 10,
            Event::Forked(f) if f.reason == crate::ForkReason::Rewind => 10,
            Event::Rewound(_) => 10,
            Event::Feedback(_) => 11,
            Event::SessionStart(p) if p.outside_frame || p.policy.is_some() => 4,
            Event::System(s) if s.memory_layout.is_some() => 9,
            Event::System(s)
                if s.context
                    .as_ref()
                    .is_some_and(|c| !c.instructions.is_empty()) =>
            {
                9
            }
            Event::User(u)
                if u.content
                    .iter()
                    .any(|b| matches!(b, crate::Block::Skill(_))) =>
            {
                9
            }
            Event::CaptureStart(_)
            | Event::Transcript(_)
            | Event::CaptureEnd(_)
            | Event::CaptureDelivered(_) => 3,
            Event::ProcessEnded(_) | Event::ProcessStopped(_) | Event::ProcessTyped(_) => 5,
            Event::AssistantPartial(_) => 7,
            Event::Answer(a) if a.reason.is_some() => 7,
            Event::Assistant(a) if a.stop == crate::StopReason::Interrupted => 7,
            Event::BrowserControl(_) => 8,
            // A type this build does not know was written by a newer
            // revision; the file must say at least this build's.
            Event::Unknown(_) => SCHEMA_REVISION,
            _ => 1,
        }
    }
}

/// A context record that says something of the screen (revision 13).
fn screened(c: &crate::RequestContext) -> bool {
    c.screen.is_some() || c.screen_skipped.is_some() || c.screen_failed.is_some()
}

/// An attachment with a size in pixels (revision 11).
fn sized_picture(b: &crate::Block) -> bool {
    matches!(b, crate::Block::Attachment(a) if a.width.is_some() || a.height.is_some())
}

impl Revised for Compacted {
    fn revision(&self) -> u32 {
        match &self.summary {
            Some(s) if !s.carry.is_empty() => 2,
            _ => 1,
        }
    }
}

impl Revised for Attempt {
    fn revision(&self) -> u32 {
        self.error.as_ref().map_or(1, Revised::revision)
    }
}

impl Revised for TurnEnd {
    fn revision(&self) -> u32 {
        self.error.as_ref().map_or(1, Revised::revision)
    }
}

impl Revised for StepStart {
    fn revision(&self) -> u32 {
        let scopes = self.tools.iter().flatten().filter_map(|t| t.scope.as_ref());
        let tools = scopes.map(Revised::revision).max().unwrap_or(1);
        match self.vision {
            true => tools.max(12),
            false => tools,
        }
    }
}

impl Revised for ApprovalRequest {
    fn revision(&self) -> u32 {
        let scope = self.scope.as_ref().map_or(1, |s| s.kind.revision());
        match self.rule {
            crate::ApprovalRule::Sensitive => scope.max(6),
            _ => scope,
        }
    }
}

impl Revised for ScopeKind {
    fn revision(&self) -> u32 {
        match self {
            ScopeKind::Audio | ScopeKind::Typing => 3,
            ScopeKind::Screen | ScopeKind::App | ScopeKind::Store => 4,
            ScopeKind::Memory => 9,
            ScopeKind::Session => 10,
            _ => 1,
        }
    }
}

impl Revised for ErrorInfo {
    fn revision(&self) -> u32 {
        if self.retry_after_ms.is_some() {
            2
        } else {
            1
        }
    }
}
