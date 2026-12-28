// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A transcript written out: paragraphs, labels, times and gap lines.

use harness_core::capture::{CaptureSource, GapReason};
use harness_senses::transcript::render::*;

fn seg(source: CaptureSource, start_ms: u64, end_ms: u64, text: &str) -> Segment {
    Segment {
        source,
        start_ms,
        end_ms,
        text: text.into(),
        forced: false,
        speaker: None,
    }
}

fn gap(at_ms: u64, ms: u64, reason: GapReason) -> Gap {
    Gap {
        source: None,
        at_ms,
        ms,
        reason,
    }
}

use CaptureSource::{Mic, System};

// T-AUD-21-1
#[test]
fn render_two_sources_golden() {
    let segments = [
        seg(System, 0, 2_000, "Welcome everyone."),
        seg(Mic, 2_500, 4_000, "Thanks, glad to be here."),
        seg(System, 4_200, 6_000, "First item is the budget."),
        seg(System, 7_000, 9_000, "It is tight."),
        seg(Mic, 65_000, 67_000, "One question."),
    ];
    let got = render(&segments, &[], &Style::plain("en"));
    let want = "[00:00] Them: Welcome everyone.\n\
                [00:02] Me: Thanks, glad to be here.\n\
                [00:04] Them: First item is the budget. It is tight.\n\
                [01:05] Me: One question.";
    assert_eq!(got, want);
    let alone = render(
        &segments[2..4],
        &[],
        &Style {
            times: false,
            ..Style::plain("de")
        },
    );
    assert_eq!(alone, "First item is the budget. It is tight.");
    assert_eq!(labels("pt-BR"), ("Eu", "Eles"));
    assert_eq!(labels("ja"), ("Me", "Them"));
    assert_eq!(
        (clock(65_000), clock(3_605_000)),
        ("01:05".to_string(), "1:00:05".to_string())
    );
}

// T-AUD-21-2
#[test]
fn render_gap_lines_by_reason() {
    let segments = [
        seg(Mic, 0, 1_000, "Start."),
        seg(Mic, 800_000, 801_000, "End."),
    ];
    let gaps = [
        gap(250_000, 12_000, GapReason::Lost),
        gap(265_000, 8_000, GapReason::Lost),
        gap(400_000, 180_000, GapReason::Paused),
        gap(720_000, 720_000, GapReason::Slept),
        gap(790_000, 5_000, GapReason::Silent),
        gap(795_000, 1_000, GapReason::Rebuilt),
    ];
    let got = render(&segments, &gaps, &Style::plain("en"));
    let want = "[00:00] Start.\n\
                [04:10] (about 20 seconds were not captured)\n\
                [06:40] (paused for about 3 minutes)\n\
                [12:00] (the computer slept for about 12 minutes)\n\
                [13:20] End.";
    assert_eq!(got, want);
    let one = render(
        &[],
        &[gap(0, 61_000, GapReason::Paused)],
        &Style::plain("en"),
    );
    assert_eq!(one, "[00:00] (paused for about 1 minute)");
}

// T-AUD-21-3
#[test]
fn render_joins_same_source_under_20s_and_600_characters() {
    let long = "word ".repeat(100);
    let segments = [
        seg(Mic, 0, 1_000, "one"),
        seg(Mic, 20_999, 22_000, "two"),
        seg(Mic, 42_000, 43_000, "three"),
        seg(Mic, 44_000, 45_000, long.trim()),
        seg(Mic, 46_000, 47_000, long.trim()),
    ];
    assert_eq!(turns(&segments), [0..2, 2..4, 4..5]);
    let forced = [
        Segment {
            forced: true,
            ..seg(Mic, 0, 15_000, long.trim())
        },
        seg(Mic, 15_000, 16_000, long.trim()),
    ];
    assert_eq!(turns(&forced).len(), 1);
    assert_eq!(turns(&forced)[0], 0..2);
}
