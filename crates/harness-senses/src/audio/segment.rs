// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where speech starts and ends in one source (rules AUD-11, AUD-12): one
//! speech probability, in percent, per 32 ms frame. The speech worker runs
//! this; the harness tests it.

mod cuts;
#[cfg(test)]
mod tests;

pub use cuts::{cut_at_limit, plan_cuts, Cut};

use harness_core::capture::CaptureKind;

/// The voice detector's frame: 512 samples at 16 kHz.
pub const VAD_FRAME_MS: u64 = 32;
/// How far before its first speech a segment starts.
const LOOK_BACK_MS: u64 = 480;
/// Speech frames that confirm a candidate.
const CONFIRM: u32 = 3;
/// What is added after the start of the closing silence.
const TAIL_MS: u64 = 96;
/// A closed segment with less speech is dropped.
const SHORT_MS: u32 = 250;
/// A segment this many frames long is cut (15,008 ms).
pub(crate) const LIMIT_FRAMES: usize = 469;

/// A closed stretch of speech, in milliseconds of the source's timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    /// Its start.
    pub start_ms: u64,
    /// Its end.
    pub end_ms: u64,
    /// Detected speech in it.
    pub speech_ms: u32,
    /// Cut at the length limit; the next one goes on from here.
    pub forced: bool,
}

/// What the segmenter threw away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SegCounters {
    /// Candidates that never had three speech frames.
    pub candidates_discarded: u32,
    /// Segments with under 250 ms of speech.
    pub short: u32,
}

#[derive(Clone, Debug)]
enum Open {
    Idle,
    /// Not yet confirmed: its first frame.
    Candidate {
        first: u64,
    },
    /// Confirmed, from this time.
    Segment {
        start_ms: u64,
    },
}

/// Voice activity segmentation of one source.
#[derive(Clone, Debug)]
pub struct Segmenter {
    closing: u32,
    start: u8,
    end: u8,
    frame: u64,
    open: Open,
    /// The open stretch's frames, from its first one.
    trace: Vec<u8>,
    speech: u32,
    silence: u32,
    /// The end of the last segment.
    floor: u64,
    counters: SegCounters,
}

impl Segmenter {
    /// For `kind`: a meeting closes on 19 silent frames, dictation and
    /// voice input on 25. Thresholds in percent.
    pub fn new(kind: &CaptureKind, start_percent: u8, end_percent: u8) -> Self {
        Segmenter {
            closing: if *kind == CaptureKind::Meeting {
                19
            } else {
                25
            },
            start: start_percent,
            end: end_percent,
            frame: 0,
            open: Open::Idle,
            trace: Vec::new(),
            speech: 0,
            silence: 0,
            floor: 0,
            counters: SegCounters::default(),
        }
    }

    /// One frame's speech probability, in percent.
    pub fn push(&mut self, percent: u8) -> Option<Stretch> {
        let i = self.frame;
        self.frame += 1;
        let speech = percent >= self.start;
        if matches!(self.open, Open::Idle) {
            if !speech {
                return None;
            }
            self.open = Open::Candidate { first: i };
            (self.trace, self.speech, self.silence) = (Vec::new(), 0, 0);
        }
        self.trace.push(percent);
        self.speech += u32::from(speech);
        self.silence = if percent < self.end {
            self.silence + 1
        } else {
            0
        };
        match self.open {
            Open::Candidate { first } if self.speech >= CONFIRM => {
                let start_ms = (VAD_FRAME_MS * first)
                    .saturating_sub(LOOK_BACK_MS)
                    .max(self.floor);
                self.open = Open::Segment { start_ms };
                None
            }
            Open::Candidate { .. } if self.silence >= self.closing => {
                self.counters.candidates_discarded += 1;
                self.open = Open::Idle;
                None
            }
            Open::Segment { start_ms } if self.silence >= self.closing => {
                let quiet_from = self.frame - u64::from(self.silence);
                let s = self.close(start_ms, VAD_FRAME_MS * quiet_from + TAIL_MS);
                (s.speech_ms >= SHORT_MS).then_some(s).or_else(|| {
                    self.counters.short += 1;
                    None
                })
            }
            Open::Segment { start_ms } if self.trace.len() >= LIMIT_FRAMES => {
                Some(self.cut(start_ms))
            }
            _ => None,
        }
    }

    /// Cut the open segment at the limit; the rest goes on, confirmed.
    fn cut(&mut self, start_ms: u64) -> Stretch {
        let at = cut_at_limit(&self.trace).frame;
        let first = self.frame - self.trace.len() as u64;
        let rest = self.trace.split_off(at);
        let before = self.trace.iter().filter(|p| **p >= self.start).count() as u32;
        let end_ms = VAD_FRAME_MS * (first + at as u64);
        let out = Stretch {
            start_ms,
            end_ms,
            speech_ms: before * VAD_FRAME_MS as u32,
            forced: true,
        };
        self.trace = rest;
        self.speech -= before;
        self.floor = end_ms;
        self.open = Open::Segment { start_ms: end_ms };
        out
    }

    fn close(&mut self, start_ms: u64, end_ms: u64) -> Stretch {
        let s = Stretch {
            start_ms,
            end_ms,
            speech_ms: self.speech * VAD_FRAME_MS as u32,
            forced: false,
        };
        self.floor = end_ms;
        self.open = Open::Idle;
        s
    }

    /// Stop or key release: close what is open. Short speech is kept.
    pub fn flush(&mut self) -> Option<Stretch> {
        let last = VAD_FRAME_MS * self.frame;
        let quiet = VAD_FRAME_MS * (self.frame - u64::from(self.silence)) + TAIL_MS;
        let end_ms = match self.silence {
            0 => last,
            _ => quiet.min(last),
        };
        match self.open {
            Open::Segment { start_ms } => Some(self.close(start_ms, end_ms)),
            Open::Candidate { first } if self.speech > 0 => {
                let start_ms = (VAD_FRAME_MS * first)
                    .saturating_sub(LOOK_BACK_MS)
                    .max(self.floor);
                Some(self.close(start_ms, end_ms))
            }
            _ => {
                self.open = Open::Idle;
                None
            }
        }
    }

    /// What was thrown away so far.
    pub fn counters(&self) -> SegCounters {
        self.counters
    }
}
