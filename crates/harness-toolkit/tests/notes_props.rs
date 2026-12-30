// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The cut, over generated texts (MEM-25.3).

use harness_toolkit::files::notes::cut_notes;

struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> usize {
        (self.next() % n.max(1)) as usize
    }
}

// T-MEM-25-2
#[test]
fn cut_never_splits_a_character_or_passes_the_cap() {
    const PIECES: &[&str] = &["a", "é", "漢", "🙂", "\n", " ", "z"];
    let mut g = Gen(0x5eed_0825);
    for cap in [600, 2_048, 4_096] {
        for _ in 0..2_000 {
            let target = g.below(10_001);
            let mut text = String::new();
            while text.len() < target {
                text.push_str(PIECES[g.below(PIECES.len() as u64)]);
            }
            let got = cut_notes(&text, cap, "Design", "AGENTS.md", true);
            let n = match got.rfind("(cut: ") {
                Some(at) if text.len() > cap => {
                    let rest = &got[at + 6..];
                    rest[..rest.find(' ').unwrap()].parse::<usize>().unwrap()
                }
                _ => text.len(),
            };
            assert!(text.is_char_boundary(n), "never inside a character");
            let shown = &text[..n];
            assert!(got.starts_with(shown));
            assert!(text.starts_with(shown), "a prefix");
            assert!(shown.len() <= cap, "{} > {cap}", shown.len());
        }
    }
}
