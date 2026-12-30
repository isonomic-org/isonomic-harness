// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The assembler over many random meetings: numbers and times.

use harness_core::capture::{CaptureKind, CaptureSource};
use harness_senses::transcript::*;

const WORDS: &[&str] = &[
    "budget", "next", "slide", "we", "ship", "friday", "thanks", "the", "plan", "um",
];

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// Segments of both sources, each source in order of time, interleaved.
fn meeting(rng: &mut Rng) -> Vec<HeardSegment> {
    let mut at = [0u64; 2];
    let mut out = Vec::new();
    for _ in 0..60 {
        let source = if rng.next(2) == 0 {
            Source::Mic
        } else {
            Source::System
        };
        let i = source as usize;
        // Recognisers may overlap a little with the last segment.
        let start = (at[i] + rng.next(3_000)).saturating_sub(300);
        let end = start + 200 + rng.next(6_000);
        at[i] = end;
        let n = 1 + rng.next(6) as usize;
        let text: Vec<&str> = (0..n)
            .map(|_| WORDS[rng.next(WORDS.len() as u64) as usize])
            .collect();
        out.push(HeardSegment {
            source,
            start_ms: start,
            end_ms: end,
            text: text.join(" "),
            speech_ms: (end - start) as u32,
            local: [None, Some(10), Some(35), Some(90)][rng.next(4) as usize],
            ..HeardSegment::default()
        });
    }
    out
}

fn run(heard: Vec<HeardSegment>) -> Vec<Segment> {
    let both = [CaptureSource::Mic, CaptureSource::System];
    let mut a = Assembler::for_kind(&CaptureKind::Meeting, &both, Vec::new());
    let mut out = Vec::new();
    for h in heard {
        let at = h.end_ms;
        out.extend(a.take(h));
        out.extend(a.release(at));
    }
    out.extend(a.finish());
    out
}

// T-AUD-10-1
#[test]
fn assembler_numbers_dense_and_sources_ordered() {
    let mut rng = Rng(3);
    for _ in 0..200 {
        let kept = run(meeting(&mut rng));
        for (i, s) in kept.iter().enumerate() {
            assert_eq!(s.n, i as u32 + 1);
        }
        for source in [Source::Mic, Source::System] {
            let mine: Vec<&Segment> = kept.iter().filter(|s| s.source == source).collect();
            assert!(mine
                .windows(2)
                .all(|w| w[0].end_ms <= w[1].start_ms || w[0].start_ms <= w[1].start_ms));
        }
    }
}

// T-AUD-21-4
#[test]
fn times_never_overlap_per_source() {
    let mut rng = Rng(11);
    for _ in 0..200 {
        let kept = run(meeting(&mut rng));
        for source in [Source::Mic, Source::System] {
            let mine: Vec<&Segment> = kept.iter().filter(|s| s.source == source).collect();
            for w in mine.windows(2) {
                assert!(w[0].end_ms <= w[1].start_ms, "{:?}", (w[0], w[1]));
            }
            assert!(mine.iter().all(|s| s.start_ms <= s.end_ms));
        }
    }
}
