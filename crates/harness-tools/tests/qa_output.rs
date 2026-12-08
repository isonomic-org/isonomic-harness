// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The output limit over many shapes of result: text of any width of
//! character, many blocks, sizes around the limit. A cut result stays near
//! the limit, keeps its head and tail, and never splits a character.

use harness_core::*;
use harness_tools::{limit_output, ToolDone};

/// A small deterministic generator, so a failure names its seed.
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn text(&mut self, len: usize) -> String {
        const CHARS: [char; 6] = ['a', 'é', '中', '😀', '\n', 'z'];
        let mut s = String::new();
        while s.len() < len {
            s.push(CHARS[self.below(CHARS.len() as u64) as usize]);
        }
        s
    }
}

fn text_of(done: &ToolDone) -> String {
    done.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The room a marker and the joins between blocks may take past the limit.
const SLACK: usize = 64;

#[test]
fn one_text_of_any_size_is_cut_near_the_limit_and_keeps_its_ends() {
    for seed in 1..400u64 {
        let mut g = Gen(seed * 7919);
        let max = 16 + g.below(4096) as usize;
        let len = g.below(3 * max as u64) as usize;
        let text = g.text(len);
        let done = limit_output(ToolDone::ok(text.clone()), max);
        let out = text_of(&done);
        if text.len() <= max {
            assert_eq!(out, text, "seed {seed}: text that fits is kept whole");
            assert!(done.truncated.is_none(), "seed {seed}");
            continue;
        }
        let cut = done.truncated.expect("a cut result records the cut");
        assert_eq!(cut.original_bytes as usize, text.len(), "seed {seed}");
        assert!(
            out.len() <= max + SLACK,
            "seed {seed}: {} bytes out for a limit of {max}",
            out.len()
        );
        let head = cut.head_bytes as usize;
        let tail = cut.tail_bytes as usize;
        assert!(
            head + tail <= max,
            "seed {seed}: kept {head}+{tail} of {max}"
        );
        assert!(
            out.starts_with(&text[..head]),
            "seed {seed}: the head stays"
        );
        assert!(
            out.ends_with(&text[text.len() - tail..]),
            "seed {seed}: the tail stays"
        );
    }
}

#[test]
fn many_text_blocks_are_cut_as_one_and_stay_in_order() {
    for seed in 1..200u64 {
        let mut g = Gen(seed * 104_729);
        let max = 32 + g.below(2048) as usize;
        let blocks: Vec<Block> = (0..1 + g.below(40))
            .map(|_| {
                let len = g.below(400) as usize;
                Block::text(g.text(len))
            })
            .collect();
        let whole: String = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        let done = ToolDone {
            content: blocks,
            ..ToolDone::ok("")
        };
        let done = limit_output(done, max);
        let out = text_of(&done);
        assert!(
            out.len() <= max + SLACK,
            "seed {seed}: {} bytes out for a limit of {max} ({} in)",
            out.len(),
            whole.len()
        );
        if let Some(cut) = done.truncated {
            let head = cut.head_bytes as usize;
            assert!(whole.is_char_boundary(head), "seed {seed}");
            assert!(
                out.starts_with(&whole[..head]),
                "seed {seed}: the head stays"
            );
        } else {
            assert_eq!(out, whole, "seed {seed}");
        }
    }
}

#[test]
fn a_result_of_many_large_json_blocks_stays_near_the_limit() {
    let max = 4096;
    let big = Value::String("x".repeat(10_000));
    let content: Vec<Block> = (0..500)
        .map(|_| Block::Json { value: big.clone() })
        .collect();
    let done = ToolDone {
        content,
        ..ToolDone::ok("")
    };
    let done = limit_output(done, max);
    let size: usize = done
        .content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.len(),
            Block::Json { .. } => 10_002,
            _ => 0,
        })
        .sum();
    assert!(size <= max + SLACK, "{size} bytes out for a limit of {max}");
    assert!(done.truncated.is_some());
}

#[test]
fn a_multi_megabyte_result_is_cut_quickly() {
    let text = "line of output\n".repeat(400_000);
    let started = std::time::Instant::now();
    let done = limit_output(ToolDone::ok(text), 64 * 1024);
    assert!(text_of(&done).len() <= 64 * 1024 + SLACK);
    assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
}
