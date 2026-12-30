// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! One capture of a dictation fixture: its events, in order, outside any
//! turn.

use crate::recorder::{Ctx, Recorder};
use harness_core::capture::*;
use harness_core::*;

pub(super) struct Take<'a> {
    pub(super) r: &'a mut Recorder,
    pub(super) s: &'a Ctx,
    pub(super) id: CaptureId,
    pub(super) n: u32,
    pub(super) speech_ms: u64,
}

impl<'a> Take<'a> {
    pub(super) fn start(r: &'a mut Recorder, s: &'a Ctx, id: &str, kind: CaptureKind) -> Self {
        Self::start_as(r, s, id, kind, |_| {})
    }

    /// The same capture again, for its events after a turn.
    pub(super) fn resume(r: &'a mut Recorder, s: &'a Ctx, id: &CaptureId) -> Self {
        Take {
            r,
            s,
            id: id.clone(),
            n: 0,
            speech_ms: 0,
        }
    }

    /// [`Take::start`], with its `capture.start` changed by `edit`.
    pub(super) fn start_as(
        r: &'a mut Recorder,
        s: &'a Ctx,
        id: &str,
        kind: CaptureKind,
        edit: impl FnOnce(&mut CaptureStart),
    ) -> Self {
        let mut take = Take {
            r,
            s,
            id: CaptureId::from(id),
            n: 0,
            speech_ms: 0,
        };
        let mut start = CaptureStart {
            capture: take.id.clone(),
            kind,
            sources: vec![CaptureSource::Mic],
            role: Some("accurate".into()),
            language: Some("en".into()),
            title: None,
            by: Decider {
                scope: DeciderScope::Shell,
                app: None,
            },
            slow: false,
            system_scope: None,
            system_path: None,
            scope_fallback: false,
            mic_mode: None,
            device: None,
            device_fallback: false,
            channel: None,
            vocabulary_cut: false,
        };
        edit(&mut start);
        take.emit(Event::CaptureStart(start));
        take
    }

    /// A capture's events belong to no turn and no step.
    pub(super) fn emit(&mut self, event: Event) {
        let mut at = self.s.clone();
        (at.turn, at.step) = (None, None);
        self.r.emit(&at, event);
    }

    pub(super) fn heard(&mut self, times: (u64, u64), text: &str, said: Option<&str>) {
        self.heard_from(CaptureSource::Mic, times, text, said);
    }

    pub(super) fn heard_from(
        &mut self,
        source: CaptureSource,
        (start_ms, end_ms): (u64, u64),
        text: &str,
        said: Option<&str>,
    ) {
        self.n += 1;
        self.speech_ms += end_ms - start_ms;
        self.r.advance(end_ms - start_ms);
        self.emit(Event::Transcript(Transcript {
            capture: self.id.clone(),
            n: self.n,
            source,
            start_ms,
            end_ms,
            text: text.into(),
            said: said.map(Into::into),
            language: Some("en".into()),
            forced: false,
            speaker: None,
        }));
    }

    pub(super) fn end(&mut self, reason: CaptureStop, duration_ms: u64) -> CaptureEnd {
        CaptureEnd {
            capture: self.id.clone(),
            reason,
            duration_ms,
            speech_ms: self.speech_ms,
            segments: self.n,
            lost_ms: None,
            dropped: None,
            cut: None,
            glances: None,
            paused_ms: None,
            error: None,
            gap_ms: None,
            corrected: None,
            mic_modes: Vec::new(),
            mic_modes_more: false,
            languages: Vec::new(),
            ready_ms: None,
            empty: None,
            evidence: None,
        }
    }

    pub(super) fn delivered(&mut self, outcome: DeliveryOutcome, text: &str) -> CaptureDelivered {
        CaptureDelivered {
            capture: self.id.clone(),
            app: Some(AppRef {
                id: "org.example.mail".into(),
                name: "Mail".into(),
            }),
            method: None,
            chars: Some(0),
            outcome,
            polish: Some(Polish::Rules),
            text: Some(text.into()),
            error: None,
            ..CaptureDelivered::new(self.id.clone(), DeliveryOutcome::Ok)
        }
    }
}
