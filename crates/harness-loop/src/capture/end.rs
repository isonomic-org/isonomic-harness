// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The end of a capture (rule AUD-01.8): what is still held is written,
//! then `capture.end`, the mark goes away, and what follows by its kind:
//! a dictation's text is finished (`dictation.rs`), a meeting's transcript
//! becomes a turn. A dictation or a spoken message that heard nothing
//! says why (rule DIC-10).

use super::dictation::Finish;
use super::DRAIN_WAIT_MS;
use super::{watch, Capture, State};

/// A dictation's countdown runs in its last this many milliseconds.
const COUNTDOWN_MS: u64 = 30_000;
/// A dictation or a spoken message whose microphone sent nothing in this
/// long from its start fails (rule AUD-01.5).
const READY_WAIT_MS: u64 = 2_000;
use crate::machine::Session;
use crate::Output;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;

impl Capture {
    /// The payload of `capture.end`, with what is held flushed.
    fn ending(&mut self, reason: CaptureStop, error: Option<ErrorInfo>, now: Millis) -> CaptureEnd {
        let until = self.stopped.as_ref().map_or(now, |(_, at)| *at);
        let heard = self.assembler.dropped();
        let dropped = DroppedSegments {
            empty: heard.empty,
            stock: heard.stock,
            repeat: heard.repeat,
            looped: heard.looped,
            echo: heard.echo,
            short: self.short,
        };
        let (lost_ms, gap_ms) = self.gaps.totals();
        let watch = self.kind == CaptureKind::ScreenWatch;
        let corrected = self.assembler.corrected();
        CaptureEnd {
            capture: self.id.clone(),
            reason,
            duration_ms: until.saturating_sub(self.started),
            speech_ms: self.speech_ms,
            segments: self.segments,
            lost_ms: (lost_ms > 0).then_some(lost_ms),
            dropped: (dropped != DroppedSegments::default()).then_some(dropped),
            cut: (heard.cut > 0).then_some(heard.cut),
            glances: watch.then_some(self.pause.glances),
            paused_ms: watch.then(|| self.pause.paused_ms(now)),
            error,
            gap_ms: (gap_ms > 0).then_some(gap_ms),
            corrected: (corrected > 0).then_some(corrected),
            mic_modes: std::mem::take(&mut self.mic_modes),
            mic_modes_more: self.mic_modes_more,
            languages: self.assembler.languages(),
            ready_ms: None,
            empty: None,
            evidence: None,
        }
    }

    /// Why a dictation or a spoken message that ended well heard nothing
    /// (rule DIC-10.2): the microphone gave nothing for as long as it
    /// listened, or nobody spoke.
    fn empty_reason(&self, end: &CaptureEnd) -> EmptyReason {
        let listened = end.duration_ms.saturating_sub(self.ready_ms.unwrap_or(0));
        match end.lost_ms {
            Some(lost) if lost > 0 && lost + 100 >= listened => EmptyReason::MicSilent,
            _ => EmptyReason::NoSpeech,
        }
    }
}

impl Session {
    /// Write what is held and `capture.end`, take the mark away, and go on
    /// by the capture's kind.
    pub(super) fn end(&mut self, i: usize, reason: CaptureStop, error: Option<ErrorInfo>) {
        let now = self.now;
        let held = self.captures[i].assembler.finish();
        self.write_segments(i, held);
        let gaps = self.captures[i].gaps.flush();
        self.write_gaps(gaps);
        let c = &mut self.captures[i];
        let mut event = c.ending(reason.clone(), error, now);
        let goes_on = matches!(reason, CaptureStop::Stopped | CaptureStop::Limit);
        let mut empty = None;
        if c.speech() {
            event.ready_ms = c.ready_ms;
            if c.segments == 0 && goes_on {
                empty = Some(c.empty_reason(&event));
                event.empty = empty.clone();
            } else if c.segments > 0 {
                event.evidence = Some(c.evidence());
            }
        }
        c.lost_ms = event.lost_ms;
        let types = c.kind == CaptureKind::Dictation && goes_on && empty.is_none();
        let id = c.id.clone();
        let watch = c.kind == CaptureKind::ScreenWatch;
        let evidence = event.evidence.clone().unwrap_or_else(Evidence::unknown);
        self.emit_apart(Event::CaptureEnd(event));
        if !watch {
            self.out.push(Output::Indicator {
                capture: id.clone(),
                key: None,
            });
        }
        if let Some(why) = &empty {
            let code = match why {
                EmptyReason::MicSilent => "mic_silent",
                _ => "no_speech",
            };
            self.capture_notice(id.clone(), code);
        }
        if types {
            self.captures[i].state = State::Finishing(Box::new(Finish::new(now, evidence)));
            return self.target_known(i, false);
        }
        let c = self.captures.remove(i);
        if goes_on && empty.is_none() {
            self.finish_capture(&c.id, &c.kind, c.notes.as_deref());
        }
    }

    /// In a dictation's last 30 seconds, the seconds left, once a value
    /// (rule DIC-12.3).
    fn countdown(&mut self, i: usize) {
        let now = self.now;
        let c = &mut self.captures[i];
        let listened = c.awake(now).saturating_sub(c.ready_ms.unwrap_or(0));
        let left = c.limits.max_ms.saturating_sub(listened);
        if left == 0 || left > COUNTDOWN_MS {
            return;
        }
        let s = u16::try_from(left.div_ceil(1_000)).unwrap_or(u16::MAX);
        if c.countdown != Some(s) {
            c.countdown = Some(s);
            let id = c.id.clone();
            self.live(id, None, |d| d.remaining_s = Some(s));
        }
    }

    /// The session takes no more input, or is put away: every capture ends
    /// here, with `error`.
    pub(crate) fn end_captures(&mut self, error: ErrorInfo) {
        while let Some(c) = self.captures.first() {
            match c.hears() {
                true => self.cut(0, CaptureStop::Failed, Some(error.clone())),
                false => self.interrupt_finish(0, error.clone()),
            }
        }
    }

    /// The longest times, held gaps and held segments.
    pub(crate) fn tick_captures(&mut self) {
        let now = self.now;
        let past = |since: Millis, wait: u64| now.saturating_sub(since) >= wait;
        // From the back: a capture that is over leaves the list.
        for i in (0..self.captures.len()).rev() {
            if self.captures[i].hears() {
                let c = &mut self.captures[i];
                let gaps = c.gaps.due(None, c.clock(now));
                let held = c.assembler.release(c.clock(now));
                self.write_gaps(gaps);
                self.write_segments(i, held);
            }
            let pause_over = self.pause_over(&self.captures[i]);
            let c = &mut self.captures[i];
            // A dictation or a spoken message counts from its first sound.
            let started = !c.speech() || c.ready_ms.is_some();
            let quiet = c.limits.silence_ms.is_some_and(|most| {
                started && !c.paused(now) && c.awake(now).saturating_sub(c.heard_at) >= most
            });
            let capped = match c.speech() {
                true => c
                    .ready_ms
                    .is_some_and(|r| c.awake(now).saturating_sub(r) >= c.limits.max_ms),
                false => watch::over(c, now),
            };
            let mute = c.speech() && c.ready_ms.is_none() && past(c.started, READY_WAIT_MS);
            match c.state {
                State::Listening if mute => {
                    let why = "The microphone did not start.";
                    let error = ErrorInfo::new(errors::SENSES_UNAVAILABLE, why);
                    self.cut(i, CaptureStop::Failed, Some(error));
                }
                State::Listening if capped && c.speech() => {
                    let id = c.id.clone();
                    self.drain(i, CaptureStop::Limit);
                    self.capture_notice(id, "cap_reached");
                }
                State::Listening if pause_over || quiet || capped => {
                    self.drain(i, CaptureStop::Limit)
                }
                State::Listening if started && c.speech() => self.countdown(i),
                State::Draining => {
                    let stopped = c.stopped.as_ref().map_or(c.started, |(_, at)| *at);
                    let listened = stopped.saturating_sub(c.started);
                    let wait = listened.clamp(*DRAIN_WAIT_MS.start(), *DRAIN_WAIT_MS.end());
                    if past(stopped, wait) {
                        let why = "The rest of what was said was not written down in time.";
                        let error = ErrorInfo::new(errors::SPEECH_FAILED, why);
                        self.cut(i, CaptureStop::Failed, Some(error));
                    }
                }
                State::Finishing(_) => self.tick_finish(i),
                _ => {}
            }
        }
    }
}
