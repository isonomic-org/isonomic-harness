// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The input level a meter shows (rule AUD-04).

/// One push per 100 ms of samples. Floats only as sample input.
#[derive(Clone, Debug, Default)]
pub struct Meter {
    previous: f64,
}

impl Meter {
    /// A meter at 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// The level, 0 to 100, after these samples: the root mean square of
    /// the finite ones in decibels from -60 to 0, smoothed with the last.
    pub fn push(&mut self, samples: &[f32]) -> u8 {
        let finite: Vec<f64> = samples
            .iter()
            .filter(|s| s.is_finite())
            .map(|&s| f64::from(s))
            .collect();
        let rms = match finite.len() {
            0 => 0.0,
            n => (finite.iter().map(|s| s * s).sum::<f64>() / n as f64).sqrt(),
        };
        let db = if rms > 0.0 { 20.0 * rms.log10() } else { -60.0 };
        let value = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
        self.previous = 0.3 * self.previous + 0.7 * value;
        (100.0 * self.previous).round() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::Meter;

    // T-AUD-04-1
    #[test]
    fn meter_maps_rms_to_level() {
        assert_eq!(Meter::new().push(&[0.0; 1_600]), 0);
        // Full scale is 0 dB: value 1, smoothed from 0 to 70.
        let mut m = Meter::new();
        assert_eq!(m.push(&[1.0; 1_600]), 70);
        assert_eq!(m.push(&[1.0; 1_600]), 91);
        // 0.1 is -20 dB: value 2/3.
        assert_eq!(Meter::new().push(&[0.1; 1_600]), 47);
        assert_eq!(Meter::new().push(&[0.0001; 1_600]), 0);
    }

    // T-AUD-04-2
    #[test]
    fn meter_ignores_non_finite_samples() {
        let mut odd = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
        odd.extend([0.1; 1_597]);
        assert_eq!(Meter::new().push(&odd), Meter::new().push(&[0.1; 1_597]));
        assert_eq!(Meter::new().push(&[f32::NAN; 1_600]), 0);
    }
}
