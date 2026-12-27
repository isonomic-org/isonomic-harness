// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The time limits of processes: what is due for one of them now.

use super::Limits;
use harness_core::Millis;

/// What is due for a process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// It reached its life limit: end it.
    Life,
    /// It was silent too long: end it.
    Silence,
    /// It ended and nobody read it for the kept time: forget it.
    Forget,
}

/// The clocks of one process, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clocks {
    /// When it started.
    pub started: Millis,
    /// Its last output, read or write.
    pub touched: Millis,
    /// When it ended, if it has.
    pub ended: Option<Millis>,
}

/// What is due now. A running process: `Life` before `Silence`. An ended
/// one: `Forget`. A limit of 0 is never due.
pub fn due(limits: &Limits, clocks: &Clocks, now: Millis) -> Option<Due> {
    let past = |from: Millis, s: u64| s > 0 && now.saturating_sub(from) >= s * 1000;
    match clocks.ended {
        Some(at) => past(at, limits.kept_s).then_some(Due::Forget),
        None if past(clocks.started, limits.life_s) => Some(Due::Life),
        None if past(clocks.touched, limits.silence_s) => Some(Due::Silence),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-SHL-11-1
    #[test]
    fn life_comes_before_silence_and_an_ended_process_is_forgotten() {
        let l = Limits::DEFAULT;
        let c = |started, touched, ended| Clocks {
            started,
            touched,
            ended,
        };
        assert_eq!(due(&l, &c(0, 0, None), 899_999), None);
        assert_eq!(due(&l, &c(0, 0, None), 900_000), Some(Due::Silence));
        assert_eq!(due(&l, &c(0, 3_000_000, None), 3_599_999), None);
        assert_eq!(due(&l, &c(0, 3_599_000, None), 3_600_000), Some(Due::Life));
        assert_eq!(due(&l, &c(0, 0, None), 3_600_000), Some(Due::Life));
        assert_eq!(due(&l, &c(0, 0, Some(10)), 1_800_009), None);
        assert_eq!(due(&l, &c(0, 0, Some(10)), 1_800_010), Some(Due::Forget));
        let off = Limits {
            life_s: 0,
            silence_s: 0,
            kept_s: 0,
        };
        assert_eq!(due(&off, &c(0, 0, None), u64::MAX), None);
        assert_eq!(due(&off, &c(0, 0, Some(0)), u64::MAX), None);
    }
}
