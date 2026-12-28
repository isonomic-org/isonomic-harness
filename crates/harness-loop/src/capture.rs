// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures (`docs/captures.md`): a recording a person started, from its
//! start to the end of what is done with it. A capture belongs to no turn:
//! it runs beside one, and neither waits for the other.
//!
//! A capture is *listening*, then *draining* once it was stopped (what was
//! already said is still written down), then *ended*. A dictation goes on,
//! *finishing*: its text is shaped for the app it is for, cleaned up by a
//! model when the preset asks, and inserted or copied by the host; it is
//! done once the log says what became of it (`capture/dictation.rs`).

use crate::machine::Session;
use crate::{Output, Refusal};
use harness_core::capture::*;
use harness_core::*;
use harness_senses::capture::{indicator_key, GapMerger, Limits};
use harness_senses::transcript::{Assembler, Segment};
use harness_senses::SpeechRole;

mod delivered;
mod dictation;
mod end;
mod finish;
mod hear;
mod seal;
mod text;
mod types;
mod watch;

use delivered::interrupted;
pub use delivered::outcome_of;
use dictation::Finish;
pub(crate) use finish::{standard, Mark};

pub use types::*;
pub use watch::limit_due;

/// A dictation stopped sooner than this after its start was a slip of the
/// finger: it is thrown away.
pub const TAP_MS: Millis = 300;
/// How long after its stop a capture may take to write down the rest: as
/// long as it listened, within these. Nothing it still hears extends that,
/// so a listener that missed the stop is let go too; and speech that began
/// after the stop is never written, however long the drain runs.
pub const DRAIN_WAIT_MS: std::ops::RangeInclusive<Millis> = 120_000..=1_200_000;
/// How long a dictation that ended waits for its target.
pub const FOCUS_WAIT_MS: Millis = 5_000;
/// How long the host may take to insert or copy a dictation's text before
/// it counts as broken off.
pub const TYPING_WAIT_MS: Millis = 30_000;
/// The longest tail a listener keeps after a dictation's stop.
const TAIL_MS: u64 = 600;
/// The most microphone modes a `capture.end` lists.
const MIC_MODES_MAX: usize = 16;

#[derive(Debug, PartialEq)]
enum State {
    Listening,
    Draining,
    /// A dictation's `capture.end` is written; its text is being finished.
    Finishing(Box<Finish>),
}

/// An open capture.
pub(crate) struct Capture {
    id: CaptureId,
    kind: CaptureKind,
    sources: Vec<CaptureSource>,
    language: Option<String>,
    started: Millis,
    limits: Limits,
    state: State,
    /// Why it was stopped, and when.
    stopped: Option<(CaptureStop, Millis)>,
    /// What the person typed beside it.
    notes: Option<String>,
    assembler: Assembler,
    gaps: GapMerger,
    /// A dictation's segments, for its text.
    said: Vec<Segment>,
    segments: u32,
    speech_ms: u64,
    /// The sources whose partial shows.
    partials: Vec<CaptureSource>,
    mic_modes: Vec<MicModeAt>,
    mic_modes_more: bool,
    short: u32,
    /// Slept time, and the capture time a written slept gap reaches.
    slept_ms: u64,
    slept_until: u64,
    /// Capture time, pauses and sleep left out, of the last final.
    heard_at: u64,
    /// The targets the host read, at the start and at the stop.
    targets: Vec<Target>,
    /// Capture time of the microphone's first sound, for a dictation or a
    /// spoken message.
    ready_ms: Option<u64>,
    /// The last countdown value sent.
    countdown: Option<u16>,
    /// Locked hands-free.
    locked: bool,
    /// The person's terms, as written.
    vocabulary: Vec<String>,
    /// The app's dictation settings.
    dictation: DictationSpec,
    /// Its `capture.end.lost_ms`.
    lost_ms: Option<u64>,
    /// Pauses, and a screen watch's glances.
    pause: watch::Run,
}

impl Capture {
    fn hears(&self) -> bool {
        matches!(self.state, State::Listening | State::Draining)
    }

    fn paused(&self, now: Millis) -> bool {
        self.state == State::Listening && self.pause.paused_until(now).is_some()
    }

    /// Time since the start: what the listener's `at_ms` counts.
    fn clock(&self, now: Millis) -> u64 {
        now.saturating_sub(self.started)
    }

    /// Whether speech that began at capture time `start_ms` was said while
    /// the meeting was paused, or after it was stopped: none of it may be
    /// written (rules AUD-28.5, AUD-01.17). What began before is kept.
    fn unheard(&self, start_ms: u64) -> bool {
        let meeting = self.kind == CaptureKind::Meeting;
        let open = self.pause.open().map(|(since, _)| self.clock(since));
        // A dictation's listener goes on for a short tail after the stop.
        let tail = if meeting { 0 } else { TAIL_MS };
        let stopped = self.stopped.as_ref().map(|(_, at)| self.clock(*at) + tail);
        (meeting && self.pause.holds(start_ms, open)) || stopped.is_some_and(|at| start_ms >= at)
    }

    /// Time it listened: pauses and sleep left out.
    fn awake(&self, now: Millis) -> u64 {
        self.clock(now)
            .saturating_sub(self.pause.paused_ms(now))
            .saturating_sub(self.slept_ms)
    }

    /// A dictation or a spoken message: it starts when the microphone's
    /// first sound arrives, and runs to its cap from there.
    fn speech(&self) -> bool {
        matches!(self.kind, CaptureKind::Dictation | CaptureKind::VoiceInput)
    }
}

impl Session {
    /// The captures that listen, or whose text is not yet typed.
    pub fn captures(&self) -> Vec<CaptureInfo> {
        let now = self.now;
        let info = |c: &Capture| CaptureInfo {
            session: self.id.clone(),
            capture: c.id.clone(),
            kind: c.kind.clone(),
            sources: c.sources.clone(),
            started_at: c.started,
            paused_until: c.pause.paused_until(now),
            segments: c.segments,
            phase: match &c.state {
                State::Listening if c.paused(now) && c.kind != CaptureKind::ScreenWatch => {
                    CapturePhase::Paused
                }
                State::Listening if c.speech() && c.ready_ms.is_none() => CapturePhase::Starting,
                State::Listening if c.locked => CapturePhase::Locked,
                State::Listening => CapturePhase::Listening,
                State::Draining => CapturePhase::Transcribing,
                State::Finishing(f) => f.phase(),
            },
        };
        self.captures.iter().map(info).collect()
    }

    pub(crate) fn capture(&mut self, input: CaptureInput) {
        let (id, input) = match input {
            CaptureInput::Start {
                spec,
                role,
                max_ms,
                by,
                opened,
            } => return self.start_capture(spec, role, max_ms, by, opened),
            CaptureInput::Interrupt => return self.end_captures(interrupted()),
            CaptureInput::Paused { capture, until } => return self.pause(&capture, until),
            CaptureInput::Watched {
                capture,
                reason,
                glances,
                paused_ms,
                error,
            } => return self.watched(&capture, reason, (glances, paused_ms), error),
            CaptureInput::Finish { capture, notes } => return self.finish_again(&capture, notes),
            CaptureInput::Redact { capture } => return self.redact(&capture),
            CaptureInput::Heard { ref capture, .. }
            | CaptureInput::Stop { ref capture, .. }
            | CaptureInput::Revoked { ref capture }
            | CaptureInput::Fail { ref capture, .. }
            | CaptureInput::Target { ref capture, .. }
            | CaptureInput::Locked { ref capture }
            | CaptureInput::Delivered { ref capture, .. } => (capture.clone(), input),
        };
        let Some(i) = self.captures.iter().position(|c| c.id == id) else {
            if let CaptureInput::Delivered { report, .. } = input {
                if report.redelivery && self.redelivered(&id, report) {
                    return;
                }
            }
            return self.out.push(Output::Refused(Refusal::NotOpen));
        };
        let hears = self.captures[i].hears();
        let finishing = matches!(self.captures[i].state, State::Finishing(_));
        match input {
            CaptureInput::Heard { heard, .. } if hears => self.heard(i, heard),
            CaptureInput::Stop { discard, notes, .. } if hears => {
                if notes.is_some() {
                    self.captures[i].notes = notes;
                }
                self.stop_capture(i, discard)
            }
            CaptureInput::Stop { discard: true, .. } if finishing => self.cancel_finish(i),
            CaptureInput::Revoked { .. } if hears => self.cut(i, CaptureStop::Revoked, None),
            CaptureInput::Fail { error, .. } if hears => {
                self.cut(i, CaptureStop::Failed, Some(error))
            }
            CaptureInput::Target { target, .. } if self.captures[i].targets.len() < 2 => {
                self.captures[i].targets.push(target);
                if finishing {
                    self.target_known(i, false);
                }
            }
            CaptureInput::Locked { .. } if self.captures[i].state == State::Listening => {
                self.captures[i].locked = true;
                self.phase(id, CapturePhase::Locked);
            }
            CaptureInput::Delivered {
                generation, report, ..
            } if finishing => self.delivered(i, generation, report),
            _ => self.out.push(Output::Refused(Refusal::NotOpen)),
        }
    }

    /// The person removed a dictation's text: `capture.redacted`.
    fn redact(&mut self, capture: &CaptureId) {
        let open = self.captures.iter().any(|c| c.id == *capture);
        let known = self.events.iter().any(|e| {
            matches!(&e.event, Event::CaptureStart(s) if s.capture == *capture
                && s.kind == CaptureKind::Dictation)
        });
        if !known || open {
            return self.out.push(Output::Refused(Refusal::NotOpen));
        }
        self.emit_apart(Event::CaptureRedacted(CaptureRedacted {
            capture: capture.clone(),
        }));
        // The session's own copy of the log holds the text no more; the
        // host writes the same events over the stored ones.
        for e in harness_log::capture::redaction(&self.events, capture) {
            let at = self
                .events
                .iter()
                .position(|old| old.session == e.session && old.seq == e.seq);
            if let Some(i) = at {
                self.events[i] = e;
            }
        }
        self.rebuild_view();
    }

    fn start_capture(
        &mut self,
        spec: CaptureSpec,
        role: SpeechRole,
        max_ms: u64,
        by: Decider,
        opened: Opened,
    ) {
        let id = CaptureId::new(self.next_id("cap"));
        let watch = spec.kind == CaptureKind::ScreenWatch;
        let info = opened.info;
        self.emit_apart(Event::CaptureStart(CaptureStart {
            capture: id.clone(),
            kind: spec.kind.clone(),
            sources: spec.sources.clone(),
            role: (!watch).then(|| role.as_str().to_owned()),
            language: spec.language.clone(),
            title: spec.title.clone(),
            by,
            slow: opened.slow,
            system_scope: info.system_scope,
            system_path: info.system_path,
            scope_fallback: info.scope_fallback,
            mic_mode: info.mic_mode,
            device: info.device,
            device_fallback: info.device_fallback,
            channel: info.channel,
            vocabulary_cut: opened.vocabulary_cut,
        }));
        let vocabulary = spec.vocabulary.iter().map(|t| t.written.clone()).collect();
        let assembler = Assembler::for_kind(&spec.kind, &spec.sources, spec.vocabulary);
        let speech = matches!(spec.kind, CaptureKind::Dictation | CaptureKind::VoiceInput);
        self.captures.push(Capture {
            id: id.clone(),
            limits: Limits::of(&spec.kind, max_ms, None),
            kind: spec.kind,
            sources: spec.sources,
            language: spec.language,
            started: self.now,
            state: State::Listening,
            stopped: None,
            notes: None,
            assembler,
            gaps: GapMerger::new(id.clone()),
            said: Vec::new(),
            segments: 0,
            speech_ms: 0,
            partials: Vec::new(),
            mic_modes: Vec::new(),
            mic_modes_more: false,
            short: 0,
            slept_ms: 0,
            slept_until: 0,
            heard_at: 0,
            targets: Vec::new(),
            ready_ms: None,
            countdown: None,
            locked: false,
            vocabulary,
            dictation: spec.dictation.unwrap_or_default(),
            lost_ms: None,
            pause: watch::Run::default(),
        });
        let phase = match speech {
            true => CapturePhase::Starting,
            false => CapturePhase::Listening,
        };
        self.phase(id, phase);
    }

    fn phase(&mut self, capture: CaptureId, phase: CapturePhase) {
        self.live(capture, None, |d| d.phase = Some(phase));
    }

    fn live(
        &mut self,
        capture: CaptureId,
        source: Option<CaptureSource>,
        set: impl FnOnce(&mut CaptureDelta),
    ) {
        let mut delta = CaptureDelta {
            session: self.id.clone(),
            capture,
            after_seq: self.seq,
            source,
            level: None,
            partial: None,
            phase: None,
            trouble: None,
            queued_ms: None,
            remaining_s: None,
            notice: None,
        };
        set(&mut delta);
        self.out.push(Output::Capture(delta));
    }

    /// Show the capture's mark again, as it is now.
    fn mark(&mut self, i: usize) {
        let c = &self.captures[i];
        let key = indicator_key(&c.sources, c.paused(self.now));
        let capture = c.id.clone();
        self.out.push(Output::Indicator {
            capture,
            key: Some(key),
        });
    }

    fn stop_capture(&mut self, i: usize, discard: bool) {
        let c = &self.captures[i];
        let listening = c.state == State::Listening;
        let slip = listening
            && c.kind == CaptureKind::Dictation
            && self.now.saturating_sub(c.started) < TAP_MS;
        if discard || slip {
            self.cut(i, CaptureStop::Cancelled, None);
        } else if listening {
            self.drain(i, CaptureStop::Stopped);
        }
    }

    /// Stop listening, and wait for the rest of what was said.
    fn drain(&mut self, i: usize, why: CaptureStop) {
        self.unpause(i);
        let now = self.now;
        let c = &mut self.captures[i];
        c.state = State::Draining;
        c.stopped = Some((why, now));
        let (id, focus) = (c.id.clone(), c.kind == CaptureKind::Dictation);
        self.out.push(Output::StopListening {
            capture: id.clone(),
            cancel: false,
            focus,
        });
        self.phase(id, CapturePhase::Transcribing);
    }

    /// End it now: nothing more is written down.
    fn cut(&mut self, i: usize, why: CaptureStop, error: Option<ErrorInfo>) {
        self.unpause(i);
        self.out.push(Output::StopListening {
            capture: self.captures[i].id.clone(),
            cancel: true,
            focus: false,
        });
        self.clear_partials(i);
        self.captures[i].assembler.finish();
        self.end(i, why, error);
    }
}
