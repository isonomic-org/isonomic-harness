// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Gaps and lost sound become `capture.gap` payloads (rule AUD-01.6): one
//! pending gap per source and reason, grown by the next one that starts
//! within 5 s of its end, and written when it is due.

use harness_core::capture::{CaptureGap, CaptureSource, GapReason};
use harness_core::CaptureId;

/// A pending gap grows by one that starts this soon after its end.
pub const JOIN_MS: u64 = 5_000;

/// Merges gaps of one capture.
#[derive(Clone, Debug)]
pub struct GapMerger {
    capture: CaptureId,
    pending: Vec<CaptureGap>,
    lost_ms: u64,
    gap_ms: u64,
}

impl GapMerger {
    /// The merger of `capture`'s gaps.
    pub fn new(capture: CaptureId) -> Self {
        GapMerger {
            capture,
            pending: Vec::new(),
            lost_ms: 0,
            gap_ms: 0,
        }
    }

    /// A gap was heard: what it makes due. Paused and slept gaps, and
    /// gaps of every source, are due at once.
    pub fn push(
        &mut self,
        source: Option<CaptureSource>,
        at_ms: u64,
        ms: u64,
        reason: GapReason,
    ) -> Vec<CaptureGap> {
        let mut out = Vec::new();
        if source.is_none() || matches!(reason, GapReason::Paused | GapReason::Slept) {
            let gap = CaptureGap {
                capture: self.capture.clone(),
                source,
                at_ms,
                ms,
                reason,
            };
            out.push(self.count(gap));
            return out;
        }
        let same = |g: &CaptureGap| g.source == source;
        // Another reason on the same source makes the pending one due.
        let other = |g: &CaptureGap| same(g) && g.reason != reason;
        out.extend(self.take(other));
        match self
            .pending
            .iter_mut()
            .find(|g| same(g) && g.reason == reason)
        {
            Some(g) if at_ms <= g.at_ms + g.ms + JOIN_MS => g.ms += ms,
            Some(_) => {
                out.extend(self.take(|g| same(g) && g.reason == reason));
                self.pending.push(CaptureGap {
                    capture: self.capture.clone(),
                    source,
                    at_ms,
                    ms,
                    reason,
                });
            }
            None => self.pending.push(CaptureGap {
                capture: self.capture.clone(),
                source,
                at_ms,
                ms,
                reason,
            }),
        }
        out
    }

    /// A final of `source` arrived, or `capture_ms` passed: what is due.
    pub fn due(&mut self, source: Option<&CaptureSource>, capture_ms: u64) -> Vec<CaptureGap> {
        self.take(|g| source == g.source.as_ref() || capture_ms >= g.at_ms + g.ms + JOIN_MS)
    }

    /// Everything pending, at the end.
    pub fn flush(&mut self) -> Vec<CaptureGap> {
        self.take(|_| true)
    }

    /// The written gaps so far: `(lost_ms, gap_ms)`.
    pub fn totals(&self) -> (u64, u64) {
        (self.lost_ms, self.gap_ms)
    }

    fn take(&mut self, due: impl Fn(&CaptureGap) -> bool) -> Vec<CaptureGap> {
        let (now, keep): (Vec<_>, Vec<_>) = self.pending.drain(..).partition(|g| due(g));
        self.pending = keep;
        now.into_iter().map(|g| self.count(g)).collect()
    }

    fn count(&mut self, gap: CaptureGap) -> CaptureGap {
        match gap.reason {
            GapReason::Lost => self.lost_ms += gap.ms,
            _ => self.gap_ms += gap.ms,
        }
        gap
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CaptureSource::Mic;

    #[test]
    fn close_gaps_grow_and_far_ones_are_written() {
        let mut m = GapMerger::new(CaptureId::from("cap_0001"));
        assert!(m.push(Some(Mic), 1_000, 40, GapReason::Lost).is_empty());
        assert!(m.push(Some(Mic), 2_000, 60, GapReason::Lost).is_empty());
        let far = m.push(Some(Mic), 20_000, 20, GapReason::Lost);
        assert_eq!((far.len(), far[0].ms, far[0].at_ms), (1, 100, 1_000));
        let other = m.push(Some(Mic), 20_100, 500, GapReason::Silent);
        assert_eq!(other[0].ms, 20);
        assert_eq!(m.due(Some(&Mic), 21_000).len(), 1);
        let paused = m.push(None, 30_000, 3_000, GapReason::Paused);
        assert_eq!(paused.len(), 1);
        assert_eq!(m.totals(), (120, 3_500));
    }
}
