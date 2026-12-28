// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A scripted meeting heard on both sources: every echo of the speakers in
//! the microphone goes, and every line of the person's own stays.

use harness_core::capture::{CaptureKind, CaptureSource};
use harness_senses::transcript::*;

const THEIRS: &[&str] = &[
    "let us start with the quarterly numbers",
    "revenue grew by twelve percent this quarter",
    "the new office opens in march",
    "we hired four engineers last month",
    "support tickets went down again",
    "the mobile release slipped one week",
];

const MINE: &[&str] = &[
    "can you share the slide again",
    "I have a question about hiring",
    "my team can help with testing",
    "let me check with finance",
];

// T-AUD-18-4
#[test]
fn scripted_meeting_drops_every_echo_and_no_own_line() {
    let both = [CaptureSource::Mic, CaptureSource::System];
    let mut a = Assembler::for_kind(&CaptureKind::Meeting, &both, Vec::new());
    let mut kept = Vec::new();
    let mut own = 0;
    for i in 0..30u64 {
        let at = i * 20_000;
        let line = THEIRS[i as usize % THEIRS.len()];
        let said = |source, start_ms, text: &str, local| HeardSegment {
            source,
            start_ms,
            end_ms: start_ms + 4_000,
            text: text.into(),
            speech_ms: 3_500,
            local,
            ..HeardSegment::default()
        };
        kept.extend(a.take(said(Source::System, at, line, None)));
        // The microphone hears the same line a little later and quieter.
        let echo = said(Source::Mic, at + 120, line, Some(5 + (i % 16) as u8));
        kept.extend(a.take(echo));
        if i % 5 == 2 && own < 12 {
            for j in 0..2 {
                let text = MINE[(own + j) % MINE.len()];
                let local = Some(60 + ((own * 7) % 41) as u8);
                kept.extend(a.take(said(
                    Source::Mic,
                    at + 8_000 + j as u64 * 5_000,
                    text,
                    local,
                )));
            }
            own += 2;
        }
        kept.extend(a.release(at + 19_000));
    }
    kept.extend(a.finish());
    let mic: Vec<&Segment> = kept.iter().filter(|s| s.source == Source::Mic).collect();
    let sys = kept.iter().filter(|s| s.source == Source::System).count();
    assert_eq!((mic.len(), sys, own), (12, 30, 12));
    assert!(mic.iter().all(|s| MINE.contains(&s.text.as_str())));
    assert_eq!(a.dropped().echo, 30);
}
