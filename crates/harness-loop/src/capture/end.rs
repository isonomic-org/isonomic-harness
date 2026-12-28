// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The end of a capture (rule AUD-01.8): what is still held is written,
//! then `capture.end`, the mark goes away, and what follows by its kind:
//! a dictation's text is typed, a meeting's transcript becomes a turn.

use super::{untyped, watch, Capture, Handed, State};
use super::{DRAIN_WAIT_MS, FOCUS_WAIT_MS, TYPING_WAIT_MS};
use crate::machine::Session;
use crate::Output;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_senses::dictate::Style;
use harness_senses::{Inserted, SenseError};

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
        let event = c.ending(reason.clone(), error, now);
        c.state = State::Ended(now);
        let goes_on = matches!(reason, CaptureStop::Stopped | CaptureStop::Limit);
        let types = c.kind == CaptureKind::Dictation && goes_on;
        let ready = c.said.is_empty() || c.focus.is_some();
        let id = c.id.clone();
        let watch = c.kind == CaptureKind::ScreenWatch;
        self.emit_apart(Event::CaptureEnd(event));
        if !watch {
            self.out.push(Output::Indicator {
                capture: id,
                key: None,
            });
        }
        if types {
            if ready {
                self.hand_over(i);
            }
            return;
        }
        let c = self.captures.remove(i);
        if goes_on {
            self.finish_capture(&c.id, &c.kind, c.notes.as_deref());
        }
    }

    /// Clean up a dictation's text and hand it over to be typed, or write
    /// down why it is not.
    pub(super) fn hand_over(&mut self, i: usize) {
        let now = self.now;
        let c = &mut self.captures[i];
        let id = c.id.clone();
        let (app, error, text) = match c.focus.take() {
            Some(Ok(at)) => {
                let text = c.text(at.style);
                if !text.trim().is_empty() {
                    c.state = State::Finishing(
                        now,
                        Handed {
                            app: at.app.clone(),
                            text: text.clone(),
                            typing: false,
                        },
                    );
                    self.out.push(Output::Deliver {
                        capture: id.clone(),
                        text,
                        at,
                    });
                    return self.phase(id, super::CapturePhase::Inserting);
                }
                (Some(at.app), None, text)
            }
            Some(Err(e)) => (None, Some(e.into()), c.text(Style::Sentences)),
            None => (None, None, String::new()),
        };
        self.captures.remove(i);
        self.emit_apart(Event::CaptureDelivered(untyped(id, app, text, error)));
    }

    pub(super) fn delivered(&mut self, i: usize, result: Result<Inserted, SenseError>) {
        let c = self.captures.remove(i);
        let State::Finishing(_, handed) = c.state else {
            return;
        };
        let event = match result {
            Ok(done) => CaptureDelivered {
                capture: c.id.clone(),
                app: Some(done.app),
                method: Some(done.method),
                chars: Some(done.chars as u64),
                outcome: DeliveryOutcome::Ok,
                polish: Some(Polish::Rules),
                text: Some(handed.text),
                error: None,
                ..CaptureDelivered::new(c.id.clone(), DeliveryOutcome::Ok)
            },
            Err(e) => untyped(c.id, Some(handed.app), handed.text, Some(e.into())),
        };
        self.emit_apart(Event::CaptureDelivered(event));
    }

    /// The session takes no more input, or is put away: every capture ends
    /// here, with `error`.
    pub(crate) fn end_captures(&mut self, error: ErrorInfo) {
        while let Some(c) = self.captures.first() {
            if c.hears() {
                self.cut(0, CaptureStop::Failed, Some(error.clone()));
                continue;
            }
            let c = self.captures.remove(0);
            let (app, text, typing) = match c.state {
                State::Finishing(_, handed) => (Some(handed.app), handed.text, handed.typing),
                _ => (None, c.text(Style::Sentences), false),
            };
            let mut event = untyped(c.id, app, text, Some(error.clone()));
            if event.outcome != DeliveryOutcome::Empty {
                event.outcome = match typing {
                    true => DeliveryOutcome::Unknown,
                    false => DeliveryOutcome::Failed,
                };
                event.chars = (!typing).then_some(0);
            }
            self.emit_apart(Event::CaptureDelivered(event));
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
            let quiet = c.limits.silence_ms.is_some_and(|most| {
                !c.paused(now) && c.awake(now).saturating_sub(c.heard_at) >= most
            });
            match c.state {
                State::Listening if pause_over || quiet || watch::over(c, now) => {
                    self.drain(i, CaptureStop::Limit)
                }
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
                State::Ended(at) if past(at, FOCUS_WAIT_MS) => {
                    c.focus = Some(Err(SenseError::new(
                        errors::SENSES_UNAVAILABLE,
                        "Typing did not answer.",
                    )));
                    self.hand_over(i);
                }
                State::Finishing(at, ref handed) if past(at, TYPING_WAIT_MS) => {
                    let (code, why) = match handed.typing {
                        true => (
                            errors::TYPING_UNFINISHED,
                            "Typing did not answer. Some of the text may be there.",
                        ),
                        false => (errors::TYPING_FAILED, "Typing did not begin."),
                    };
                    self.delivered(i, Err(SenseError::new(code, why)));
                }
                _ => {}
            }
        }
    }
}
