// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an engine stop left out of the log of a session's captures.

use super::interrupted;
use crate::machine::Session;
use harness_core::capture::*;
use harness_core::*;
use harness_senses::dictation::{self, Rules, ShapeInput};
use std::collections::BTreeMap;

/// What the log holds of a capture that is not finished in it.
#[derive(Default)]
struct Sealed {
    types: bool,
    ended: bool,
    language: Option<String>,
    until: u64,
    speech: u64,
    lines: Vec<String>,
}

impl Session {
    /// Write what an engine stop left out of the log of the session's own
    /// captures.
    pub(crate) fn seal_captures(&mut self) {
        let mut open: BTreeMap<CaptureId, Sealed> = BTreeMap::new();
        for e in self.events.iter().filter(|e| e.session == self.id) {
            match &e.event {
                Event::CaptureStart(s) => {
                    let sealed = Sealed {
                        types: s.kind == CaptureKind::Dictation,
                        language: s.language.clone(),
                        ..Sealed::default()
                    };
                    open.insert(s.capture.clone(), sealed);
                }
                Event::Transcript(t) => {
                    if let Some(s) = open.get_mut(&t.capture) {
                        s.until = s.until.max(t.end_ms);
                        s.speech += t.end_ms.saturating_sub(t.start_ms);
                        s.lines.push(t.text.clone());
                        s.language = s.language.take().or_else(|| t.language.clone());
                    }
                }
                Event::CaptureEnd(end) => {
                    let goes_on = matches!(end.reason, CaptureStop::Stopped | CaptureStop::Limit);
                    match open.get_mut(&end.capture) {
                        Some(s) if s.types && goes_on && end.empty.is_none() => s.ended = true,
                        _ => {
                            open.remove(&end.capture);
                        }
                    }
                }
                Event::CaptureDelivered(d) => {
                    open.remove(&d.capture);
                }
                _ => {}
            }
        }
        for (capture, s) in open {
            self.emit_apart(match s.ended {
                false => Event::CaptureEnd(CaptureEnd {
                    capture,
                    reason: CaptureStop::Failed,
                    duration_ms: s.until,
                    speech_ms: s.speech,
                    segments: s.lines.len() as u32,
                    lost_ms: None,
                    dropped: None,
                    cut: None,
                    glances: None,
                    paused_ms: None,
                    error: Some(interrupted()),
                    gap_ms: None,
                    corrected: None,
                    mic_modes: Vec::new(),
                    mic_modes_more: false,
                    languages: Vec::new(),
                    ready_ms: None,
                    empty: None,
                    evidence: None,
                }),
                true if s.lines.is_empty() => Event::CaptureDelivered(CaptureDelivered {
                    chars: Some(0),
                    ..CaptureDelivered::new(capture, DeliveryOutcome::Empty)
                }),
                // Rule DIC-19.8: the rules' text is kept.
                true => {
                    let segments: Vec<&str> = s.lines.iter().map(String::as_str).collect();
                    let evidence = dictation::evidence_for(s.language.as_deref(), &[]);
                    let rules = Rules {
                        style: Style::Sentences,
                        tone: None,
                        evidence,
                        spoken: self.cfg.preset.capture.spoken.clone(),
                        vocabulary: &[],
                        fillers: None,
                        replacements: &[],
                    };
                    let text = dictation::shape(&ShapeInput {
                        segments: &segments,
                        rules,
                    })
                    .text;
                    Event::CaptureDelivered(CaptureDelivered {
                        chars: Some(0),
                        polish: Some(Polish::Rules),
                        text: Some(text),
                        error: Some(interrupted()),
                        ..CaptureDelivered::new(capture, DeliveryOutcome::Kept)
                    })
                }
            });
        }
    }
}
