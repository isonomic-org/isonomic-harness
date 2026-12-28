// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Frames of sound by their headers (rule AUD-02): 320 samples of 16 kHz,
//! one channel, 16-bit, so 20 ms each.

use crate::transcript::Source;
use crate::Heard;
use harness_core::capture::Trouble;

/// Samples per frame.
pub const FRAME_SAMPLES: u32 = 320;
/// A frame's length.
pub const FRAME_MS: u64 = 20;
/// A frame this far from where its number puts it is late.
const DRIFT_MS: u64 = 100;

/// The header of one frame. The harness never sees the samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameHeader {
    /// Its source.
    pub source: Source,
    /// Its number, from 0 per source.
    pub seq: u64,
    /// The capture time of its first sample.
    pub at_ms: u64,
}

/// Finds missing, repeated and late frames from headers.
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    next: [u64; 2],
    slow: [bool; 2],
    reordered: u64,
}

impl Tracker {
    /// A tracker for a new capture.
    pub fn new() -> Self {
        Self::default()
    }

    /// `Lost` for a jump, `Trouble {slow}` once per source for drift;
    /// nothing otherwise.
    pub fn push(&mut self, h: FrameHeader) -> Vec<Heard> {
        let i = h.source as usize;
        let next = self.next[i];
        if h.seq < next {
            self.reordered += 1;
            return Vec::new();
        }
        let mut out = Vec::new();
        if h.seq > next {
            let ms = FRAME_MS * (h.seq - next);
            let at_ms = h.at_ms.saturating_sub(ms);
            out.push(Heard::Lost {
                source: h.source,
                at_ms,
                ms,
            });
        }
        self.next[i] = h.seq + 1;
        if h.at_ms.abs_diff(FRAME_MS * h.seq) > DRIFT_MS && !self.slow[i] {
            self.slow[i] = true;
            out.push(Heard::Trouble {
                source: h.source,
                kind: Trouble::Slow,
            });
        }
        out
    }

    /// The number expected next from `source`.
    pub fn next_seq(&self, source: &Source) -> u64 {
        self.next[*source as usize]
    }

    /// Frames dropped because their number was not above the last.
    pub fn reordered(&self) -> u64 {
        self.reordered
    }
}

/// Float samples to 16-bit: clamped to -1 to 1, a non-negative one times
/// 32,767, a negative one times 32,768, toward zero; NaN is 0.
pub fn to_i16(samples: &[f32]) -> Vec<i16> {
    let one = |s: f32| {
        if s.is_nan() {
            return 0;
        }
        let s = s.clamp(-1.0, 1.0);
        match s >= 0.0 {
            true => (s * 32_767.0) as i16,
            false => (s * 32_768.0) as i16,
        }
    };
    samples.iter().copied().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(seq: u64) -> FrameHeader {
        FrameHeader {
            source: Source::Mic,
            seq,
            at_ms: seq * FRAME_MS,
        }
    }

    // T-AUD-02-1
    #[test]
    fn tracker_reports_lost_for_seq_jump() {
        let mut t = Tracker::new();
        assert!(t.push(h(0)).is_empty());
        assert!(t.push(h(1)).is_empty());
        let lost = t.push(h(5));
        assert_eq!(
            lost,
            [Heard::Lost {
                source: Source::Mic,
                at_ms: 40,
                ms: 60
            }]
        );
        assert_eq!(t.next_seq(&Source::Mic), 6);
        assert!(t.push(h(3)).is_empty());
        assert_eq!((t.reordered(), t.next_seq(&Source::Mic)), (1, 6));
    }

    // T-AUD-02-2
    #[test]
    fn tracker_lost_equals_missing_frames() {
        let mut t = Tracker::new();
        let kept = [0u64, 1, 2, 7, 8, 20, 21, 50];
        let mut lost = 0;
        for seq in kept {
            for item in t.push(h(seq)) {
                if let Heard::Lost { ms, .. } = item {
                    lost += ms;
                }
            }
        }
        let missing = 51 - kept.len() as u64;
        assert_eq!(lost, missing * FRAME_MS);
        let mut late = Tracker::new();
        let far = FrameHeader { at_ms: 500, ..h(0) };
        let slow = Heard::Trouble {
            source: Source::Mic,
            kind: Trouble::Slow,
        };
        assert_eq!(late.push(far), [slow]);
        assert!(late.push(FrameHeader { at_ms: 600, ..h(1) }).is_empty());
    }

    // T-AUD-02-3
    #[test]
    fn pcm_conversion_matches_reference_values() {
        let got = to_i16(&[0.0, 1.0, -1.0, 0.5, -0.5, 2.0, -3.0, f32::NAN, 1e-6]);
        assert_eq!(
            got,
            [0, 32_767, -32_768, 16_383, -16_384, 32_767, -32_768, 0, 0]
        );
    }
}
