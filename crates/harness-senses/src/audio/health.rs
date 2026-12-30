// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A microphone that drops out between words (rule AUD-09.3), from counts
//! of samples, never the samples.

use harness_core::capture::Trouble;

/// The dropout rule.
#[derive(Clone, Debug, Default)]
pub struct Dropouts {
    started: bool,
    fired: bool,
}

impl Dropouts {
    /// A rule for a new capture.
    pub fn new() -> Self {
        Self::default()
    }

    /// One 5 s window: `samples` in it, `zeros` exact zeros among them,
    /// `lead` zeros before its first other sample. Fires once a capture,
    /// at 15 percent zeros, after the first window with sound.
    pub fn push(&mut self, samples: u32, zeros: u32, lead: u32) -> Option<Trouble> {
        if self.fired {
            return None;
        }
        let (mut samples, mut zeros) = (samples, zeros);
        if !self.started {
            if zeros >= samples {
                return None;
            }
            self.started = true;
            samples -= lead.min(samples);
            zeros -= lead.min(zeros);
        }
        let dropping = u64::from(zeros) * 100 >= 15 * u64::from(samples) && samples > 0;
        self.fired = dropping;
        dropping.then_some(Trouble::Dropouts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-AUD-09-1
    #[test]
    fn dropouts_fire_once_at_fifteen_percent() {
        let mut d = Dropouts::new();
        assert_eq!(d.push(80_000, 11_000, 0), None);
        assert_eq!(d.push(80_000, 12_000, 0), Some(Trouble::Dropouts));
        assert_eq!(d.push(80_000, 40_000, 0), None);
    }

    // T-AUD-09-2
    #[test]
    fn dropouts_ignore_leading_silence() {
        let mut d = Dropouts::new();
        assert_eq!(d.push(80_000, 80_000, 80_000), None);
        // 60,000 zeros lead into the first sound; of the 20,000 left, 1,000.
        assert_eq!(d.push(80_000, 61_000, 60_000), None);
        assert_eq!(d.push(80_000, 13_000, 0), Some(Trouble::Dropouts));
    }
}
