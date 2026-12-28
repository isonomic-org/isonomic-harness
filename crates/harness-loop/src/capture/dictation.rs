// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A dictation's finish (rules DIC-13, 14, 19, 25): once its `capture.end`
//! is written, its text is shaped by the rules for the target, cleaned up
//! by a model when the preset asks and it is quick enough, and handed to
//! the host to insert or copy. One `capture.delivered` says what became of
//! it. A cancel before the hand-over writes `cancelled`; after it, the
//! delivery is recorded as it happens.

use super::delivered::{notice_of, outcome_of};
use super::text::{cleanup_text, Cleanup};
use super::{CapturePhase, DeliveryReport, State, Target, FOCUS_WAIT_MS, TYPING_WAIT_MS};
use crate::machine::Session;
use crate::Output;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_preset::{CaptureTarget, Delivery};
use harness_senses::dictation::Shaped;

/// A clean-up shows as polishing once it has run this long.
const POLISHING_SHOWS_MS: Millis = 150;

/// What a dictation's finish is doing.
#[derive(Debug, PartialEq)]
pub(super) enum Stage {
    /// Waiting for the target, since this time.
    Waiting(Millis),
    /// A clean-up turn was asked for at this time; it must answer by the
    /// deadline. `shown`: the polishing phase went out.
    Polishing {
        since: Millis,
        deadline: Millis,
        shown: bool,
    },
    /// The text went to the host at this time.
    Delivering(Millis),
}

/// A finishing dictation.
#[derive(Debug, PartialEq)]
pub(super) struct Finish {
    pub(super) stage: Stage,
    /// Grows with each cancel: outputs and answers of an older one are
    /// stale.
    pub(super) generation: u32,
    pub(super) target: Option<Target>,
    pub(super) evidence: Evidence,
    pub(super) shaped: Option<Shaped>,
    /// The text handed over, and how it was cleaned up.
    pub(super) text: String,
    pub(super) polish: Polish,
    pub(super) fail: Option<PolishFail>,
    /// The clean-up ran out of time.
    pub(super) timed_out: bool,
}

impl Finish {
    pub(super) fn new(now: Millis, evidence: Evidence) -> Self {
        Finish {
            stage: Stage::Waiting(now),
            generation: 0,
            target: None,
            evidence,
            shaped: None,
            text: String::new(),
            polish: Polish::Rules,
            fail: None,
            timed_out: false,
        }
    }

    /// The phase a list shows.
    pub(super) fn phase(&self) -> CapturePhase {
        match self.stage {
            Stage::Waiting(_) => CapturePhase::Transcribing,
            Stage::Polishing { .. } => CapturePhase::Polishing,
            Stage::Delivering(_) => CapturePhase::Inserting,
        }
    }
}

impl Session {
    fn finish_of(&mut self, i: usize) -> Option<&mut Finish> {
        match &mut self.captures[i].state {
            State::Finishing(f) => Some(f),
            _ => None,
        }
    }

    /// The target the preset's `target` names, once it is known.
    fn chosen_target(&self, i: usize) -> Option<Target> {
        let c = &self.captures[i];
        match self.cfg.preset.capture.target {
            CaptureTarget::Start => c.targets.first().cloned(),
            CaptureTarget::Stop => c.targets.get(1).cloned(),
        }
    }

    /// A target arrived, or the wait for one ended: begin when it is the
    /// one that counts.
    pub(super) fn target_known(&mut self, i: usize, waited: bool) {
        let target = match self.chosen_target(i) {
            Some(t) => t,
            None if waited => self.captures[i].targets.last().cloned().unwrap_or(Target {
                app: None,
                field: None,
                style: Style::Sentences,
                refuses: Some(errors::SENSES_UNAVAILABLE),
            }),
            None => return,
        };
        let waiting = matches!(self.finish_of(i), Some(f) if matches!(f.stage, Stage::Waiting(_)));
        if waiting {
            self.begin(i, target);
        }
    }

    /// Shape the text for `target`, and clean it up or hand it over.
    fn begin(&mut self, i: usize, target: Target) {
        let now = self.now;
        let shaped = self.shape(i, &target.style);
        let cleanup = self.cleanup_path(i, &target, &shaped);
        let Some(f) = self.finish_of(i) else { return };
        let text = shaped.text.clone();
        f.shaped = Some(shaped);
        f.target = Some(target);
        if text.is_empty() {
            return self.write_delivered(i, cancelled_report(), None);
        }
        match cleanup {
            Cleanup::Rules => self.hand_over(i, text, Polish::Rules, None),
            Cleanup::Model { content, deadline } => {
                f.stage = Stage::Polishing {
                    since: now,
                    deadline: now + deadline,
                    shown: false,
                };
                let capture = self.captures[i].id.clone();
                self.inbox
                    .push_back((content, None, None, Some((capture, true))));
                if self.turn.is_none() {
                    self.claim();
                }
            }
        }
    }

    /// Hand the text over to be inserted or copied, unless the target
    /// already refuses it.
    fn hand_over(&mut self, i: usize, text: String, polish: Polish, fail: Option<PolishFail>) {
        let now = self.now;
        let copy = self.cfg.preset.capture.deliver == Delivery::Copy;
        let id = self.captures[i].id.clone();
        let Some(f) = self.finish_of(i) else { return };
        (f.text, f.polish, f.fail) = (text.clone(), polish, fail);
        let target = f.target.clone();
        let refuses = target.as_ref().and_then(|t| t.refuses);
        if let Some(code) = refuses.filter(|_| !copy) {
            let report = DeliveryReport {
                outcome: outcome_of(code),
                app: target.as_ref().and_then(|t| t.app.clone()),
                field: target.and_then(|t| t.field),
                method: None,
                chars: 0,
                clipboard: None,
                text,
                error: Some(ErrorInfo::new(code, "The text was not typed there.")),
                redelivery: false,
            };
            return self.write_delivered(i, report, None);
        }
        f.stage = Stage::Delivering(now);
        let (generation, style) = (f.generation, target.map_or(Style::Sentences, |t| t.style));
        let evidence = f.evidence.clone();
        self.out.push(match copy {
            true => Output::Copy {
                capture: id.clone(),
                generation,
                text,
            },
            false => Output::Deliver {
                capture: id.clone(),
                generation,
                text,
                style,
                evidence,
            },
        });
        self.phase(id, CapturePhase::Inserting);
    }

    /// The person cancelled while the finish runs (rule DIC-13.2). Too
    /// late once the text was handed over.
    pub(super) fn cancel_finish(&mut self, i: usize) {
        let cleanup = self.cleanup.clone();
        let id = self.captures[i].id.clone();
        let Some(f) = self.finish_of(i) else { return };
        if matches!(f.stage, Stage::Delivering(_)) {
            return;
        }
        f.generation += 1;
        self.inbox
            .retain(|(_, _, _, mark)| mark.as_ref().map(|(c, _)| c) != Some(&id));
        self.write_delivered(i, cancelled_report(), None);
        if cleanup.as_ref() == Some(&id) && self.turn.is_some() {
            self.stop(TurnStop::Cancelled, None);
        }
    }

    /// The clean-up turn ended: its reply, if it ended well.
    pub(crate) fn cleanup_ended(&mut self, capture: &CaptureId, reply: Option<String>) {
        let Some(i) = self.captures.iter().position(|c| c.id == *capture) else {
            return;
        };
        let Some(f) = self.finish_of(i) else { return };
        if !matches!(f.stage, Stage::Polishing { .. }) {
            return;
        }
        let shaped = f.shaped.clone().unwrap_or_else(|| Shaped {
            text: String::new(),
            masked: harness_senses::dictation::Masked {
                text: String::new(),
                outputs: Vec::new(),
            },
        });
        let timed_out = f.timed_out;
        let vocabulary = self.captures[i].vocabulary.clone();
        match cleanup_text(&shaped, reply.as_deref(), &vocabulary, timed_out) {
            Ok(text) => self.hand_over(i, text, Polish::Model, None),
            Err(fail) => {
                let id = self.captures[i].id.clone();
                self.capture_notice(id, "polish_fallback");
                self.hand_over(i, shaped.text, Polish::RulesFallback, Some(fail))
            }
        }
    }

    /// `CaptureInput::Delivered` for a finishing dictation.
    pub(super) fn delivered(&mut self, i: usize, generation: u32, report: DeliveryReport) {
        let Some(f) = self.finish_of(i) else { return };
        if generation != f.generation || !matches!(f.stage, Stage::Delivering(_)) {
            return;
        }
        self.write_delivered(i, report, None);
    }

    /// Write the dictation's `capture.delivered` and close it.
    fn write_delivered(&mut self, i: usize, report: DeliveryReport, lost_ms: Option<u64>) {
        let c = self.captures.remove(i);
        let State::Finishing(f) = c.state else { return };
        let lost_ms = lost_ms.or(c.lost_ms);
        let cancelled = report.outcome == DeliveryOutcome::Cancelled;
        let target = f.target.as_ref();
        let event = CaptureDelivered {
            app: report
                .app
                .clone()
                .or_else(|| target.and_then(|t| t.app.clone())),
            method: report.method.clone(),
            chars: Some(u64::from(report.chars)),
            polish: (!cancelled).then_some(f.polish.clone()),
            text: Some(report.text.clone()),
            error: report.error.clone(),
            field: report
                .field
                .clone()
                .or_else(|| target.and_then(|t| t.field.clone())),
            polish_fail: f.fail.clone(),
            style: target.map(|t| t.style.clone()).filter(|_| !cancelled),
            tone: self.tone(&c.dictation).filter(|_| !cancelled),
            language: f.evidence.language.clone().filter(|_| !cancelled),
            clipboard: report.clipboard.clone(),
            redelivery: false,
            lost_ms,
            ..CaptureDelivered::new(c.id.clone(), report.outcome.clone())
        };
        self.emit_apart(Event::CaptureDelivered(event));
        if let Some(code) = notice_of(&report.outcome) {
            self.capture_notice(c.id.clone(), code);
        }
        self.phase(c.id, CapturePhase::Done);
    }

    /// A redelivery the host made of a dictation that is over.
    pub(super) fn redelivered(&mut self, capture: &CaptureId, report: DeliveryReport) -> bool {
        let known = self.events.iter().any(|e| {
            matches!(&e.event, Event::CaptureStart(s) if s.capture == *capture
                && s.kind == CaptureKind::Dictation)
        });
        if known {
            let event = CaptureDelivered {
                app: report.app,
                field: report.field,
                method: report.method,
                chars: Some(u64::from(report.chars)),
                text: Some(report.text),
                error: report.error,
                clipboard: report.clipboard,
                redelivery: true,
                ..CaptureDelivered::new(capture.clone(), report.outcome)
            };
            self.emit_apart(Event::CaptureDelivered(event));
        }
        known
    }

    /// The finish's waits: the target, the clean-up's deadline and the
    /// polishing phase, and the host's delivery.
    pub(super) fn tick_finish(&mut self, i: usize) {
        let now = self.now;
        let cleanup = self.cleanup.clone();
        let id = self.captures[i].id.clone();
        let Some(f) = self.finish_of(i) else { return };
        match f.stage {
            Stage::Waiting(since) if now.saturating_sub(since) >= FOCUS_WAIT_MS => {
                self.target_known(i, true)
            }
            Stage::Polishing {
                since,
                deadline,
                ref mut shown,
            } => {
                let show = !*shown && now.saturating_sub(since) >= POLISHING_SHOWS_MS;
                *shown |= show;
                if now >= deadline {
                    f.timed_out = true;
                    match cleanup.as_ref() == Some(&id) && self.turn.is_some() {
                        true => self.stop(TurnStop::Cancelled, None),
                        false => {
                            self.inbox
                                .retain(|(_, _, _, m)| m.as_ref().map(|(c, _)| c) != Some(&id));
                            self.cleanup_ended(&id, None);
                        }
                    }
                } else if show {
                    self.phase(id, CapturePhase::Polishing);
                }
            }
            Stage::Delivering(since) if now.saturating_sub(since) >= TYPING_WAIT_MS => {
                let text = f.text.clone();
                let report = DeliveryReport {
                    outcome: outcome_of(errors::TYPING_UNFINISHED),
                    app: None,
                    field: None,
                    method: None,
                    chars: 0,
                    clipboard: None,
                    text,
                    error: Some(unfinished()),
                    redelivery: false,
                };
                self.write_delivered(i, report, None);
            }
            _ => {}
        }
    }

    /// The session ends with this dictation finishing: its text is kept.
    pub(super) fn interrupt_finish(&mut self, i: usize, error: ErrorInfo) {
        let rules = self.shape(i, &Style::Sentences).text;
        let Some(f) = self.finish_of(i) else { return };
        let delivering = matches!(f.stage, Stage::Delivering(_));
        let text = match f.text.is_empty() {
            true => rules,
            false => f.text.clone(),
        };
        // Text that was being typed may be there in part.
        let (outcome, error) = match delivering {
            true => (outcome_of(errors::TYPING_UNFINISHED), unfinished()),
            false => (DeliveryOutcome::Kept, error),
        };
        let report = DeliveryReport {
            outcome,
            app: None,
            field: None,
            method: None,
            chars: 0,
            clipboard: None,
            text,
            error: Some(error),
            redelivery: false,
        };
        self.write_delivered(i, report, None);
    }

    /// A notice for the person, live only.
    pub(super) fn capture_notice(&mut self, capture: CaptureId, code: &str) {
        self.live(capture, None, |d| d.notice = Some(code.to_owned()));
    }
}

/// The report of a dictation that ends with nothing typed.
fn cancelled_report() -> DeliveryReport {
    DeliveryReport {
        outcome: DeliveryOutcome::Cancelled,
        app: None,
        field: None,
        method: None,
        chars: 0,
        clipboard: None,
        text: String::new(),
        error: None,
        redelivery: false,
    }
}

/// Typing that did not finish: some of the text may be there.
fn unfinished() -> ErrorInfo {
    let why = "Typing did not answer. Some of the text may be there.";
    ErrorInfo::new(errors::TYPING_UNFINISHED, why)
}
