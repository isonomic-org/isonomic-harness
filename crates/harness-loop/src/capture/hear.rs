// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a capture hears (rule AUD-01.5): levels, partials and trouble go
//! out live and are never stored; finals become `transcript` events; gaps
//! and lost sound become `capture.gap` events; a sleep is written once and
//! ends a dictation, or a meeting that slept too long.

use super::{CaptureStop, MIC_MODES_MAX};
use crate::machine::Session;
use harness_core::capture::*;
use harness_core::*;
use harness_senses::transcript::Segment;
use harness_senses::{EndReason, Heard};

/// A partial shows at most its last this many characters.
pub const PARTIAL_MAX: usize = 500;

/// The last `PARTIAL_MAX` characters of `text`.
fn tail(text: String) -> String {
    let n = text.chars().count();
    match n > PARTIAL_MAX {
        true => text.chars().skip(n - PARTIAL_MAX).collect(),
        false => text,
    }
}

impl Session {
    pub(super) fn heard(&mut self, i: usize, heard: Heard) {
        let now = self.now;
        let paused = self.captures[i].paused(now);
        let c = &mut self.captures[i];
        let id = c.id.clone();
        match heard {
            // Paused: what was heard before goes on being written; levels
            // and partials do not show.
            Heard::Level { .. } | Heard::Partial { .. } if paused => {}
            Heard::Level { source, level } => {
                // A dictation's silence limit counts from its last sound.
                if c.speech() && level >= harness_senses::dictation::QUIET_LEVEL {
                    c.heard_at = c.awake(now);
                }
                self.live(id, Some(source.into()), |d| d.level = Some(level.min(100)));
            }
            Heard::Partial { source, text } => {
                let source: CaptureSource = source.into();
                if !c.partials.contains(&source) {
                    c.partials.push(source.clone());
                }
                self.live(id, Some(source), |d| d.partial = Some(tail(text)));
            }
            Heard::Trouble { source, kind } => {
                self.live(id, Some(source.into()), |d| d.trouble = Some(kind));
            }
            // The microphone's first sound: a dictation listens from here,
            // and its cap and silence count from here (rules DIC-06, 12).
            // One after the stop changes nothing.
            Heard::Ready { at_ms, .. } if c.speech() && c.ready_ms.is_none() && c.hears() => {
                c.ready_ms = Some(at_ms);
                c.heard_at = c.awake(now);
                let phase = match c.locked {
                    true => super::CapturePhase::Locked,
                    false => super::CapturePhase::Listening,
                };
                if c.state == super::State::Listening {
                    self.phase(id, phase);
                }
            }
            Heard::Ready { .. } => {}
            Heard::Lost { source, at_ms, ms } => {
                self.gap(i, Some(source.into()), at_ms, ms, GapReason::Lost)
            }
            // The loop writes a pause from its own clock.
            Heard::Gap {
                reason: GapReason::Paused,
                ..
            } => {}
            Heard::Gap {
                at_ms,
                ms,
                reason: GapReason::Slept,
                ..
            } => self.slept(i, at_ms, ms),
            Heard::Gap {
                source,
                at_ms,
                ms,
                reason,
            } => self.gap(i, Some(source.into()), at_ms, ms, reason),
            Heard::MicMode { at_ms, mode } => match c.mic_modes.len() < MIC_MODES_MAX {
                true => c.mic_modes.push(MicModeAt { at_ms, mode }),
                false => c.mic_modes_more = true,
            },
            Heard::Short { count } => c.short = c.short.saturating_add(count),
            // Said in a pause or after the stop: never written.
            Heard::Final(segment) if c.unheard(segment.start_ms) => {}
            Heard::Final(segment) => {
                let source: CaptureSource = segment.source.into();
                let gaps = c.gaps.due(Some(&source), c.clock(now));
                self.write_gaps(gaps);
                let c = &mut self.captures[i];
                c.heard_at = c.awake(now);
                let kept = c.assembler.take(segment);
                let mut kept: Vec<Segment> = kept.into_iter().collect();
                kept.extend(c.assembler.release(c.clock(now)));
                self.write_segments(i, kept);
                let c = &mut self.captures[i];
                if let Some(at) = c.partials.iter().position(|s| *s == source) {
                    c.partials.remove(at);
                    self.live(id, Some(source), |d| d.partial = Some(String::new()));
                }
            }
            Heard::Ended(EndReason::Cancelled) => {
                self.clear_partials(i);
                self.end(i, CaptureStop::Cancelled, None);
            }
            Heard::Ended(EndReason::Failed(e)) => {
                self.clear_partials(i);
                self.end(i, CaptureStop::Failed, Some(e.into()));
            }
            Heard::Ended(EndReason::Stopped) => {
                if c.stopped.is_none() {
                    // It stopped by itself: as if the person had.
                    self.drain(i, CaptureStop::Stopped);
                }
                let why = self.captures[i]
                    .stopped
                    .as_ref()
                    .map(|(why, _)| why.clone());
                self.end(i, why.unwrap_or(CaptureStop::Stopped), None);
            }
        }
    }

    /// A gap of a source, merged with the one before it.
    fn gap(&mut self, i: usize, source: Option<CaptureSource>, at: u64, ms: u64, why: GapReason) {
        let gaps = self.captures[i].gaps.push(source, at, ms, why);
        self.write_gaps(gaps);
    }

    /// The computer slept (rule AUD-27): written once for all sources; a
    /// dictation is cancelled, a meeting that slept too long stops.
    fn slept(&mut self, i: usize, at_ms: u64, ms: u64) {
        let c = &mut self.captures[i];
        if at_ms < c.slept_until {
            return;
        }
        c.slept_until = at_ms + ms;
        c.slept_ms += ms;
        let gaps = c.gaps.push(None, at_ms, ms, GapReason::Slept);
        let (kind, longest) = (c.kind.clone(), c.limits.sleep_max_ms);
        self.write_gaps(gaps);
        match kind {
            CaptureKind::Meeting if ms > longest => self.drain(i, CaptureStop::Limit),
            CaptureKind::Meeting => self.mark(i),
            CaptureKind::ScreenWatch => {}
            _ => self.cut(i, CaptureStop::Cancelled, None),
        }
    }

    pub(super) fn write_gaps(&mut self, gaps: Vec<CaptureGap>) {
        for g in gaps {
            self.emit_apart(Event::CaptureGap(g));
        }
    }

    /// Write kept segments as `transcript` events.
    pub(super) fn write_segments(&mut self, i: usize, kept: Vec<Segment>) {
        for s in kept {
            let c = &mut self.captures[i];
            c.segments = s.n;
            c.speech_ms += s.end_ms - s.start_ms;
            let line = Transcript {
                capture: c.id.clone(),
                n: s.n,
                source: s.source.into(),
                start_ms: s.start_ms,
                end_ms: s.end_ms,
                text: s.text.clone(),
                said: (s.said != s.text).then(|| s.said.clone()),
                language: s.language.clone(),
                forced: s.forced,
                speaker: None,
            };
            if c.kind == CaptureKind::Dictation {
                c.said.push(s);
            }
            self.emit_apart(Event::Transcript(line));
        }
    }

    /// Take away every partial that shows.
    pub(super) fn clear_partials(&mut self, i: usize) {
        let c = &mut self.captures[i];
        let id = c.id.clone();
        for source in std::mem::take(&mut c.partials) {
            self.live(id.clone(), Some(source), |d| {
                d.partial = Some(String::new())
            });
        }
    }
}
