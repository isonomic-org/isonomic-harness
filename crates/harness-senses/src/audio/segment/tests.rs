// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn run(kind: &CaptureKind, frames: &[u8]) -> (Vec<Stretch>, Segmenter) {
    let mut s = Segmenter::new(kind, 50, 35);
    let out = frames.iter().filter_map(|p| s.push(*p)).collect();
    (out, s)
}

fn frames(parts: &[(u8, usize)]) -> Vec<u8> {
    parts
        .iter()
        .flat_map(|(p, n)| std::iter::repeat_n(*p, *n))
        .collect()
}

// T-AUD-11-1
#[test]
fn segment_starts_480ms_before_first_speech_frame() {
    let trace = frames(&[(10, 40), (90, 20), (10, 30)]);
    let (out, _) = run(&CaptureKind::Meeting, &trace);
    // First speech at frame 40 (1,280 ms); silence from frame 60.
    assert_eq!(
        out,
        [Stretch {
            start_ms: 800,
            end_ms: 60 * 32 + 96,
            speech_ms: 640,
            forced: false
        }]
    );
    let early = frames(&[(10, 5), (90, 20), (10, 30)]);
    assert_eq!(run(&CaptureKind::Meeting, &early).0[0].start_ms, 0);
}

// T-AUD-11-2
#[test]
fn unconfirmed_candidate_is_discarded() {
    let trace = frames(&[(90, 2), (10, 30), (40, 3)]);
    let (out, s) = run(&CaptureKind::Meeting, &trace);
    assert!(out.is_empty());
    assert_eq!(s.counters().candidates_discarded, 1);
    // A confirmed segment of 6 frames (192 ms) of speech is short.
    let short = frames(&[(90, 6), (10, 30)]);
    let (out, s) = run(&CaptureKind::Meeting, &short);
    assert!(out.is_empty());
    assert_eq!(s.counters().short, 1);
}

// T-AUD-11-3
#[test]
fn dictation_waits_800ms_and_flush_keeps_the_tail() {
    let trace = frames(&[(90, 20), (10, 24)]);
    let (out, mut s) = run(&CaptureKind::Dictation, &trace);
    assert!(out.is_empty(), "24 silent frames do not close a dictation");
    assert_eq!(s.push(10).map(|x| x.end_ms), Some(20 * 32 + 96));
    let (out, mut s) = run(&CaptureKind::Dictation, &frames(&[(90, 20), (10, 3)]));
    assert!(out.is_empty());
    let tail = s.flush().unwrap();
    assert_eq!((tail.start_ms, tail.end_ms), (0, 20 * 32 + 96));
    // An unconfirmed candidate with speech is kept by a flush.
    let (_, mut s) = run(&CaptureKind::Dictation, &frames(&[(10, 30), (90, 2)]));
    let kept = s.flush().unwrap();
    assert_eq!(
        (kept.start_ms, kept.end_ms, kept.speech_ms),
        (30 * 32 - 480, 32 * 32, 64)
    );
}

// T-AUD-11-4
#[test]
fn segments_never_overlap_and_stay_in_range() {
    let mut seed = 7u64;
    for kind in [CaptureKind::Meeting, CaptureKind::Dictation] {
        for _ in 0..50 {
            let trace: Vec<u8> = (0..2_000)
                .map(|_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    [5, 20, 40, 60, 95][(seed >> 33) as usize % 5]
                })
                .collect();
            let (mut out, mut s) = run(&kind, &trace);
            out.extend(s.flush());
            let total = 32 * trace.len() as u64;
            for pair in out.windows(2) {
                assert!(pair[0].end_ms <= pair[1].start_ms, "{pair:?}");
            }
            for x in &out {
                assert!(x.start_ms <= x.end_ms && x.end_ms <= total + 96, "{x:?}");
            }
        }
    }
}

// T-AUD-12-1
#[test]
fn live_cut_uses_quietest_run_in_last_five_seconds() {
    let mut trace = frames(&[(90, 400), (20, 5), (90, 100)]);
    let (out, _) = run(&CaptureKind::Meeting, &trace);
    let cut = out[0];
    assert!(cut.forced);
    assert_eq!(cut.end_ms, 32 * 400);
    trace.truncate(LIMIT_FRAMES);
    assert_eq!(cut_at_limit(&trace).frame, 400);
}

// T-AUD-12-2
#[test]
fn live_cut_is_hard_when_no_quiet_run() {
    let trace = frames(&[(90, 469)]);
    assert_eq!(
        cut_at_limit(&trace),
        Cut {
            frame: 468,
            forced: true
        }
    );
    let (out, mut s) = run(&CaptureKind::Meeting, &frames(&[(90, 600)]));
    assert_eq!(
        (out[0].start_ms, out[0].end_ms, out[0].forced),
        (0, 468 * 32, true)
    );
    let rest = s.flush().unwrap();
    assert_eq!(rest.start_ms, 468 * 32);
}

// T-AUD-12-3
#[test]
fn plan_cuts_prefers_long_pause_near_thirty_seconds() {
    // 65 s: a short pause near 20 s and a long one near 29 s.
    let speech = |s: u64| (90u8, (s * 1_000 / 32) as usize);
    let trace = frames(&[speech(20), (10, 6), speech(9), (10, 40), speech(35)]);
    let cuts = plan_cuts(&trace, 35);
    assert_eq!(cuts.len(), 1);
    let near = 32 * (((20_000 / 32) + 6 + (9_000 / 32)) as u64 + 20);
    assert_eq!(cuts[0], near);
}

// T-AUD-12-4
#[test]
fn plan_cuts_leaves_short_audio_whole() {
    assert!(plan_cuts(&frames(&[(90, 1_250)]), 35).is_empty());
    let long = plan_cuts(&frames(&[(90, 3_000)]), 35);
    assert_eq!(long, [40_000, 80_000]);
}
