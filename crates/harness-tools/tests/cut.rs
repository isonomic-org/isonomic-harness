// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The middle cut, its marker and record, and the bytes one step's results
//! share.

use harness_core::offer::bytes::allowance;
use harness_core::*;
use harness_tools::{limit_kept, limit_output, ToolDone};

fn text(done: &ToolDone) -> String {
    let all = done.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    all.collect::<Vec<_>>().join("\n")
}

fn ascii(n: usize) -> String {
    (0..n).map(|i| (b'a' + (i % 26) as u8) as char).collect()
}

// T-TLS-13-1
#[test]
fn middle_cut_on_intel_cap() {
    let t = ascii(10_000);
    let cut = limit_output(ToolDone::ok(t.clone()), 2_048);
    let want = format!(
        "{}\n[cut: 7952 bytes left out]\n{}",
        &t[..1_536],
        &t[10_000 - 512..]
    );
    assert_eq!(text(&cut), want);
    let rec = cut.truncated.expect("a record");
    assert_eq!(
        (rec.original_bytes, rec.head_bytes, rec.tail_bytes),
        (10_000, 1_536, 512)
    );
}

// T-TLS-13-2
#[test]
fn cut_is_valid_utf8_and_matches_its_record() {
    let chars = ['a', 'é', '€', '😀'];
    let mut seed: u64 = 13;
    let mut next = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % n
    };
    for _ in 0..300 {
        let mut t = String::new();
        let len = next(64 * 1024) as usize;
        while t.len() < len {
            t.push(chars[next(4) as usize]);
        }
        let limit = 64 + next(16_384 - 64) as usize;
        let cut = limit_output(ToolDone::ok(t.clone()), limit);
        let got = text(&cut);
        let Some(rec) = cut.truncated else {
            assert_eq!(got, t);
            continue;
        };
        let marker_at = got.find("\n[cut: ").expect("a marker");
        let end = got[marker_at + 1..].find("]\n").expect("its end") + marker_at + 3;
        let kept = got.len() - (end - marker_at);
        assert_eq!(kept as u64, rec.head_bytes + rec.tail_bytes);
        assert!(kept <= limit);
    }
}

// T-TLS-13-3
#[test]
fn kept_result_marker_names_result_read() {
    let cut = limit_kept(ToolDone::ok(ascii(10_000)), 2_048, &CallId::from("c12"));
    assert!(
        text(&cut).contains("\n[cut: 7952 bytes left out; kept as call c12; use result_read]\n")
    );
}

/// Results cut in order to their allowance; returns the content bytes
/// recorded, markers not counted.
fn step(sizes: &[usize], cap: usize, budget: usize) -> Vec<usize> {
    let mut used = 0;
    let mut out = Vec::new();
    for n in sizes {
        let room = allowance(cap, budget, used);
        let cut = limit_output(ToolDone::ok(ascii(*n)), room);
        let bytes = match cut.truncated {
            Some(r) => (r.head_bytes + r.tail_bytes) as usize,
            None => *n,
        };
        used += bytes;
        out.push(bytes);
    }
    out
}

// T-TLS-14-1
#[test]
fn step_budget_cuts_what_comes_after_it_is_used() {
    let allowances: Vec<usize> = {
        let mut used = 0;
        (0..4)
            .map(|_| {
                let a = allowance(2_048, 6_144, used);
                used += a;
                a
            })
            .collect()
    };
    assert_eq!(allowances, [2_048, 2_048, 2_048, 256]);
    let recorded = step(&[2_048; 4], 2_048, 6_144);
    assert_eq!(recorded.iter().sum::<usize>(), 6_400);
}

// T-TLS-14-2
#[test]
fn step_budget_holds_or_results_are_at_the_floor() {
    let mut seed: u64 = 14;
    let mut next = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % n
    };
    for _ in 0..300 {
        let sizes: Vec<usize> = (0..1 + next(8)).map(|_| next(16_385) as usize).collect();
        let cap = 1_024 + next(16_384 - 1_024) as usize;
        let budget = 1_024 + next(49_152 - 1_024) as usize;
        let recorded = step(&sizes, cap, budget);
        let mut used = 0;
        for r in recorded {
            assert!(r <= cap);
            if used >= budget {
                assert!(r <= 256, "{r} after the budget");
            }
            used += r;
        }
    }
}
