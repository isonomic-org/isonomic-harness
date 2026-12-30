// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dictations as the log shows them: their rows for a history, the events
//! that take one's text out of the log, and the ones a restart left
//! without a delivery.

use harness_core::capture::{CaptureDelivered, CaptureEnd, CaptureKind, CaptureStop, Transcript};
use harness_core::*;

/// One dictation as the log shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct DictationRow {
    /// The capture.
    pub capture: CaptureId,
    /// Time of `capture.start`.
    pub started_at: Millis,
    /// Time of `capture.end`.
    pub ended_at: Option<Millis>,
    /// From `capture.end`.
    pub duration_ms: u64,
    /// The newest `capture.delivered`, redeliveries included.
    pub delivered: Option<CaptureDelivered>,
    /// Time of the first `capture.delivered`.
    pub delivered_at: Option<Millis>,
    /// A `capture.redacted` exists.
    pub redacted: bool,
}

/// Every capture of kind dictation in `events`, oldest first.
pub fn dictations(events: &[SessionEvent]) -> Vec<DictationRow> {
    let mut rows: Vec<DictationRow> = Vec::new();
    for e in events {
        let row = |id: &CaptureId, rows: &mut Vec<DictationRow>| {
            rows.iter_mut().position(|r| &r.capture == id)
        };
        match &e.event {
            Event::CaptureStart(s) if s.kind == CaptureKind::Dictation => rows.push(DictationRow {
                capture: s.capture.clone(),
                started_at: e.at,
                ended_at: None,
                duration_ms: 0,
                delivered: None,
                delivered_at: None,
                redacted: false,
            }),
            Event::CaptureEnd(end) => {
                if let Some(i) = row(&end.capture, &mut rows) {
                    rows[i].ended_at = Some(e.at);
                    rows[i].duration_ms = end.duration_ms;
                }
            }
            Event::CaptureDelivered(d) => {
                if let Some(i) = row(&d.capture, &mut rows) {
                    rows[i].delivered_at.get_or_insert(e.at);
                    rows[i].delivered = Some(d.clone());
                }
            }
            Event::CaptureRedacted(r) => {
                if let Some(i) = row(&r.capture, &mut rows) {
                    rows[i].redacted = true;
                }
            }
            _ => {}
        }
    }
    rows
}

/// The events to write back so `capture` holds no text: its `transcript`
/// events and `capture.delivered` events with `text` empty, and, for its
/// clean-up turn, the `user`, `assistant` and `attempt` events with every
/// text block empty. Same `seq`, same type, same time.
pub fn redaction(events: &[SessionEvent], capture: &CaptureId) -> Vec<SessionEvent> {
    let turns: Vec<&TurnId> = events
        .iter()
        .filter(|e| matches!(&e.event, Event::TurnStart(t) if t.capture.as_ref() == Some(capture)))
        .filter_map(|e| e.turn.as_ref())
        .collect();
    let in_turn = |e: &SessionEvent| e.turn.as_ref().is_some_and(|t| turns.contains(&t));
    let mut out = Vec::new();
    for e in events {
        let event = match &e.event {
            Event::Transcript(t) if t.capture == *capture => Event::Transcript(Transcript {
                text: String::new(),
                said: None,
                ..t.clone()
            }),
            Event::CaptureDelivered(d) if d.capture == *capture => {
                Event::CaptureDelivered(CaptureDelivered {
                    text: d.text.as_ref().map(|_| String::new()),
                    ..d.clone()
                })
            }
            Event::User(u) if in_turn(e) => Event::User(User {
                content: emptied(&u.content),
            }),
            Event::Assistant(a) if in_turn(e) => Event::Assistant(Assistant {
                content: emptied(&a.content),
                stream: Vec::new(),
                ..a.clone()
            }),
            Event::Attempt(a) if in_turn(e) => Event::Attempt(Attempt {
                content: emptied(&a.content),
                ..a.clone()
            }),
            _ => continue,
        };
        out.push(SessionEvent { event, ..e.clone() });
    }
    out
}

/// Every text block emptied; other blocks as they were.
fn emptied(blocks: &[Block]) -> Vec<Block> {
    let empty = |b: &Block| match b {
        Block::Text { .. } => Block::Text {
            text: String::new(),
        },
        Block::Reasoning { elapsed_ms, .. } => Block::Reasoning {
            text: String::new(),
            elapsed_ms: *elapsed_ms,
        },
        other => other.clone(),
    };
    blocks.iter().map(empty).collect()
}

/// Dictations with `capture.end` (stopped or limit, `empty` absent) and no
/// `capture.delivered`.
pub fn unfinished(events: &[SessionEvent]) -> Vec<CaptureId> {
    let ended = |end: &CaptureEnd| {
        matches!(end.reason, CaptureStop::Stopped | CaptureStop::Limit) && end.empty.is_none()
    };
    let rows = dictations(events);
    let mut out = Vec::new();
    for e in events {
        if let Event::CaptureEnd(end) = &e.event {
            let row = rows.iter().find(|r| r.capture == end.capture);
            if ended(end) && row.is_some_and(|r| r.delivered.is_none()) {
                out.push(end.capture.clone());
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "dictation_tests.rs"]
mod tests;
