// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What follows a capture that ended well (rule AUD-01.10 to 13): the
//! finisher of its kind decides, from the log, and a capture turn takes
//! its text. The turn starts at once when none runs, else waits in line.

use crate::machine::Session;
use crate::{Output, Refusal};
use harness_core::capture::*;
use harness_core::*;
use harness_senses::capture::{Finish, Finished, Finisher, TranscriptFinisher};
use harness_senses::transcript::render;
use std::sync::Arc;

/// The finishers a session starts with: a meeting's transcript becomes a
/// turn.
pub(crate) fn standard() -> Vec<Arc<dyn Finisher>> {
    vec![Arc::new(TranscriptFinisher)]
}

/// A capture turn waiting in line: the capture, and whether its requests
/// hold the system prompt and this turn only.
pub(crate) type Mark = Option<(CaptureId, bool)>;

impl Session {
    /// Install the finisher of a kind; the last one for a kind wins.
    pub fn set_finisher(&mut self, f: Arc<dyn Finisher>) {
        let kind = f.kind();
        self.finishers.retain(|g| g.kind() != kind);
        self.finishers.push(f);
    }

    /// Run the finisher of an ended capture: what it decides, from the log.
    pub(super) fn finish_capture(
        &mut self,
        capture: &CaptureId,
        kind: &CaptureKind,
        notes: Option<&str>,
    ) {
        let Some(f) = self.finishers.iter().find(|f| f.kind() == *kind).cloned() else {
            return;
        };
        let Some(end) = self.events.iter().rev().find_map(|e| match &e.event {
            Event::CaptureEnd(end) if end.capture == *capture => Some(end.clone()),
            _ => None,
        }) else {
            return;
        };
        let start = self.events.iter().find_map(|e| match &e.event {
            Event::CaptureStart(s) if s.capture == *capture => Some(s.clone()),
            _ => None,
        });
        let (segments, gaps) = render::from_log(&self.events, capture);
        let language = start.as_ref().and_then(|s| s.language.clone());
        let done = Finished {
            capture,
            kind,
            end: &end,
            segments: &segments,
            gaps: &gaps,
            language: language.as_deref().unwrap_or("en"),
            notes,
            title: start.as_ref().and_then(|s| s.title.as_deref()),
        };
        // An error ends the capture: the transcript stays, and the finish
        // can run again.
        if let Ok(Finish::Turn(turn)) = f.finish(&done) {
            let content = vec![Block::text(turn.text)];
            self.inbox
                .push_back((content, None, None, Some((turn.capture, turn.fresh))));
            if self.turn.is_none() {
                self.claim();
            }
        }
    }

    /// `finish_capture`: run the finish of a capture of this session that
    /// ended, again, whatever its end.
    pub(super) fn finish_again(&mut self, capture: &CaptureId, notes: Option<String>) {
        let open = self.captures.iter().any(|c| c.id == *capture);
        let ended = self
            .events
            .iter()
            .any(|e| matches!(&e.event, Event::CaptureEnd(end) if end.capture == *capture));
        let kind = self.events.iter().find_map(|e| match &e.event {
            Event::CaptureStart(s) if s.capture == *capture => Some(s.kind.clone()),
            _ => None,
        });
        match kind {
            Some(kind) if ended && !open => self.finish_capture(capture, &kind, notes.as_deref()),
            _ => self.out.push(Output::Refused(Refusal::NotOpen)),
        }
    }
}
