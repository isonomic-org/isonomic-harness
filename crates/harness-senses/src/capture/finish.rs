// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What happens to a capture's text once it ended: one [`Finisher`] per
//! kind. This crate's finisher for a meeting turns the transcript into one
//! turn of the session (rule AUD-01.12).

use crate::transcript::render::{clock, render, Gap, Segment, Style};
use harness_core::capture::{CaptureEnd, CaptureKind};
use harness_core::senses::errors;
use harness_core::{CaptureId, ErrorInfo};

/// The most bytes a capture turn's text may have.
pub const CAPTURE_TEXT_MAX: usize = 200_000;

/// An ended capture, as a finisher sees it.
#[derive(Clone, Debug)]
pub struct Finished<'a> {
    /// The capture.
    pub capture: &'a CaptureId,
    /// Its kind.
    pub kind: &'a CaptureKind,
    /// Its `capture.end`.
    pub end: &'a CaptureEnd,
    /// Its segments, read from the log.
    pub segments: &'a [Segment],
    /// Its gaps, read from the log.
    pub gaps: &'a [Gap],
    /// The session's language, for labels.
    pub language: &'a str,
    /// What the person typed beside the capture.
    pub notes: Option<&'a str>,
    /// Its title.
    pub title: Option<&'a str>,
}

/// The input of a capture turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureTurn {
    /// The capture it finishes.
    pub capture: CaptureId,
    /// Its one text block.
    pub text: String,
    /// Requests of the turn hold the system prompt and this turn only.
    pub fresh: bool,
}

/// What a finisher wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finish {
    /// The capture is done.
    Nothing,
    /// Run this turn, then it is done.
    Turn(CaptureTurn),
    /// The finisher's package reports the end itself.
    Wait,
}

/// What happens to a capture's text after `capture.end`. One per kind.
pub trait Finisher: Send + Sync {
    /// The kind it finishes.
    fn kind(&self) -> CaptureKind;
    /// Decide. An error ends the capture; the transcript stays.
    fn finish(&self, done: &Finished<'_>) -> Result<Finish, ErrorInfo>;
}

/// A meeting's finisher: the person's notes, then the transcript, as one
/// turn. Nothing when nothing was said.
pub struct TranscriptFinisher;

impl Finisher for TranscriptFinisher {
    fn kind(&self) -> CaptureKind {
        CaptureKind::Meeting
    }

    fn finish(&self, done: &Finished<'_>) -> Result<Finish, ErrorInfo> {
        if done.segments.is_empty() {
            return Ok(Finish::Nothing);
        }
        let mut text = String::new();
        if let Some(notes) = done.notes.filter(|n| !n.trim().is_empty()) {
            text.push_str(&format!("My notes:\n{notes}\n\n"));
        }
        let title = done
            .title
            .map(|t| format!(" of \"{t}\""))
            .unwrap_or_default();
        let length = clock(done.end.duration_ms);
        text.push_str(&format!("Transcript{title} ({length}):\n"));
        text.push_str(&render(
            done.segments,
            done.gaps,
            &Style::plain(done.language),
        ));
        if text.len() > CAPTURE_TEXT_MAX {
            let why = "The transcript is too long to read in one turn.";
            return Err(ErrorInfo::new(errors::CAPTURE_TOO_LONG, why));
        }
        Ok(Finish::Turn(CaptureTurn {
            capture: done.capture.clone(),
            text,
            fresh: false,
        }))
    }
}
