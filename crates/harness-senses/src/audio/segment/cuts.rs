// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a segment at the length limit is cut, and where a file is cut
//! into pieces (rule AUD-12).

use super::{LIMIT_FRAMES, VAD_FRAME_MS};

/// Where a segment that reached the limit is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    /// The first frame of the rest.
    pub frame: usize,
    /// Always: the text goes on in the next segment.
    pub forced: bool,
}

/// The last frames searched for a quiet run.
const WINDOW: usize = 156;
/// A run's length.
const RUN: usize = 5;
/// A run quieter than this (a mean under 50) is a place to cut.
const QUIET_SUM: u32 = 250;

/// The cut of an open segment's frames at the limit: at the first frame of
/// the quietest run of five in the last 156 (the latest of equals) when it
/// is quiet enough, else at frame 468.
pub fn cut_at_limit(trace: &[u8]) -> Cut {
    let from = trace.len().saturating_sub(WINDOW);
    let mut best: Option<(u32, usize)> = None;
    for at in from..trace.len().saturating_sub(RUN - 1) {
        let sum: u32 = trace[at..at + RUN].iter().map(|p| u32::from(*p)).sum();
        if best.is_none_or(|(b, _)| sum <= b) {
            best = Some((sum, at));
        }
    }
    let frame = match best {
        Some((sum, at)) if sum < QUIET_SUM && at > 0 => at,
        _ => (LIMIT_FRAMES - 1).min(trace.len()),
    };
    Cut {
        frame,
        forced: true,
    }
}

/// A piece of a file is at most this long.
const PIECE_MS: u64 = 40_000;
/// Nor shorter than this, where it can be helped.
const PIECE_MIN_MS: u64 = 5_000;
/// The best length.
const PIECE_BEST_MS: u64 = 30_000;

/// The cut points of a file, in milliseconds, in order: at the middle of
/// a pause of five frames or more, best near 30 s and long, every piece at
/// most 40 s.
pub fn plan_cuts(trace: &[u8], end_percent: u8) -> Vec<u64> {
    let total = VAD_FRAME_MS * trace.len() as u64;
    let mut pauses: Vec<(u64, u64)> = Vec::new();
    let mut run: Option<usize> = None;
    for (i, p) in trace.iter().chain([&u8::MAX]).enumerate() {
        match (*p < end_percent, run) {
            (true, None) => run = Some(i),
            (false, Some(first)) => {
                if i - first >= RUN {
                    let mid = VAD_FRAME_MS * ((first + i) / 2) as u64;
                    pauses.push((mid, VAD_FRAME_MS * (i - first) as u64));
                }
                run = None;
            }
            _ => {}
        }
    }
    let mut cuts = Vec::new();
    let mut prev = 0;
    while total - prev > PIECE_MS {
        let fits: Vec<&(u64, u64)> = pauses
            .iter()
            .filter(|(c, _)| {
                (PIECE_MIN_MS..=PIECE_MS).contains(&(c.saturating_sub(prev))) && *c > prev
            })
            .collect();
        let roomy: Vec<&(u64, u64)> = fits
            .iter()
            .copied()
            .filter(|(c, _)| total - c >= PIECE_MIN_MS)
            .collect();
        let pool = if roomy.is_empty() { fits } else { roomy };
        let score = |(c, pause): &(u64, u64)| {
            let d = c - prev;
            let off = match d > PIECE_BEST_MS {
                true => (d - PIECE_BEST_MS) / 10,
                false => (PIECE_BEST_MS - d) / 20,
            };
            (*pause).min(1_000) as i64 - off as i64
        };
        let mut best: Option<(i64, u64)> = None;
        for p in pool {
            let s = score(p);
            if best.is_none_or(|(b, _)| s > b) {
                best = Some((s, p.0));
            }
        }
        let cut = match best {
            Some((_, c)) => c,
            None if total - (prev + PIECE_MS) >= PIECE_MIN_MS => prev + PIECE_MS,
            None => prev + (total - prev) / 2 / VAD_FRAME_MS * VAD_FRAME_MS,
        };
        cuts.push(cut);
        prev = cut;
    }
    cuts
}
