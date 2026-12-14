// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The token estimate: twelfths of a token per character, by class, with
//! the overheads of messages and tools and one rounding per request.

use harness_core::*;
use harness_log::tokens::{self, Class, Rate};
use harness_log::*;

/// A small seeded generator for test loops.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = (self.0)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }

    fn below(&mut self, bound: u32) -> u32 {
        self.next() % bound.max(1)
    }
}

/// A request holding one user message with `text`, nothing else.
fn one_message(text: &str) -> ModelRequest {
    ModelRequest {
        model: "m".into(),
        params: Params {
            max_output_tokens: 256,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        system: String::new(),
        messages: vec![Message {
            role: Role::User,
            content: vec![Part::Text { text: text.into() }],
        }],
        tools: vec![],
        prefill: false,
        privacy: vec![],
        redacted: vec![],
        as_of: 0,
        hints: Default::default(),
    }
}

// T-RUN-04-1
#[test]
fn estimate_table_samples() {
    let none = Rate::default();
    assert_eq!(tokens::text_twelfths("hello world", none), 33);
    assert_eq!(tokens::text_twelfths("{\"a\":1}", none), 36);
    assert_eq!(tokens::text_twelfths("日本語", none), 36);
    assert_eq!(tokens::text_twelfths("سلام", none), 32);
    assert_eq!(tokens::text_twelfths("", none), 0);
    assert_eq!(tokens::class('\n'), Class::Plain);
    assert_eq!(tokens::class('é'), Class::Half);
    assert_eq!(tokens::class('א'), Class::TwoThirds);
    assert_eq!(tokens::class('한'), Class::Whole);
    assert_eq!(tokens::class('🙂'), Class::Whole);
    assert_eq!(tokens::class('\u{2603}'), Class::Half);
}

// T-RUN-04-2
#[test]
fn estimate_request_adds_overheads_and_margin() {
    let request = one_message("hello world");
    assert_eq!(tokens::request_twelfths(&request, Rate::default()), 33 + 48);
    assert_eq!(request.estimate_tokens(), 8);
    let empty = ModelRequest {
        messages: vec![],
        ..request.clone()
    };
    assert_eq!(empty.estimate_tokens(), 0);
    let with_system = ModelRequest {
        system: "hello world".into(),
        ..request.clone()
    };
    assert_eq!(
        tokens::request_twelfths(&with_system, Rate::default()),
        2 * (33 + 48)
    );
    assert_eq!(tokens::to_tokens(0), 0);
    assert_eq!(tokens::to_tokens(120), 11);
}

// T-RUN-04-3
#[test]
fn estimate_never_below_ascii_floor() {
    const CHARS: &[char] = &[
        'a',
        'Z',
        '7',
        ' ',
        '\n',
        '\t',
        '\u{0}',
        '\u{7f}',
        '{',
        '"',
        '.',
        'é',
        'ж',
        'ع',
        'ש',
        '日',
        '한',
        '🙂',
        '\u{2603}',
        '\u{10ffff}',
    ];
    let mut g = Lcg(0x5eed);
    for round in 0..300 {
        let len = match round {
            0 => 0,
            1 => 10_000,
            _ => g.below(10_001),
        };
        let text: String = (0..len)
            .map(|_| CHARS[g.below(CHARS.len() as u32) as usize])
            .collect();
        let ascii = text.chars().filter(char::is_ascii).count() as u64;
        let floor = ascii.div_ceil(4);
        let request = one_message(&text);
        assert!(
            request.estimate_tokens() >= floor,
            "round {round}: {} under {floor}",
            request.estimate_tokens()
        );
        for rate in [Some(1), Some(250), Some(400), Some(5_000), None] {
            let rate = Rate { per_kchar: rate };
            assert!(request.estimate_with(rate) >= floor, "round {round}");
        }
    }
}

// T-RUN-04-4
#[test]
fn estimate_uses_measured_rate() {
    let letters = "abcdefghij".repeat(100);
    let measured = Rate {
        per_kchar: Some(400),
    };
    assert_eq!(tokens::text_twelfths(&letters, measured), 4_800);
    assert_eq!(tokens::to_tokens(4_800) * 10 / 11, 400);
    assert_eq!(tokens::text_twelfths(&letters, Rate::default()), 3_000);
    let low = Rate {
        per_kchar: Some(100),
    };
    assert_eq!(tokens::text_twelfths(&letters, low), 3_000);
    let high = Rate {
        per_kchar: Some(9_000),
    };
    assert_eq!(tokens::text_twelfths(&letters, high), 12_000);
    assert_eq!(tokens::text_twelfths("a日", measured), 5 + 12);
}
