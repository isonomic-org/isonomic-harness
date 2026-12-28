// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reply text shown while it streams: never a call, always the start of
//! what is recorded, and in time with the reply's length.

use harness_tools::*;

fn names() -> Vec<String> {
    ["react", "read_file"].map(String::from).to_vec()
}

/// What shows of `text` streamed in pieces of `step` bytes (cut on
/// character boundaries).
fn shown(text: &str, step: usize) -> String {
    let mut live = LiveText::default();
    let mut out = String::new();
    let mut at = 0;
    while at < text.len() {
        let mut to = (at + step).min(text.len());
        while !text.is_char_boundary(to) {
            to += 1;
        }
        out.push_str(&live.next(&text[..to]));
        at = to;
    }
    out
}

/// What `text` is recorded as once its calls are taken out.
fn recorded(text: &str) -> String {
    without_calls(text, &text_calls(text, &names()))
}

/// What shows after each piece of `parts`.
fn after_each(parts: &[&str]) -> Vec<String> {
    let mut live = LiveText::default();
    let mut text = String::new();
    let mut out = Vec::new();
    for p in parts {
        text.push_str(p);
        out.push(live.next(&text));
    }
    out
}

const CASES: [&str; 16] = [
    "Hello <tool_call><function=react><parameter=emoji>x</parameter></function></tool_call> world",
    "Glad to help!\n\n<tool_call>\n<function=react>\n</function>\n</tool_call>\n",
    "Before <tool_call></tool_call>  after <function=react></function>\nand then some.",
    "Use `<tool_call>` tags.\n```xml\n<tool_call>\n```\nDone. <tool_call>",
    "` <tool_call> `` and more",
    "` <tool_call> ` then <function=react></function></tool_call> end",
    "~~~\n<tool_call>\n~~~\n<tool_call></tool_call>tail",
    "````\n```\n<tool_call>\n````\nout",
    "{\"city\": \"Oslo\"}",
    "{\"arguments\": {}, \"name\": \"react\"}",
    "```json\n{\"name\": \"react\"}\n```",
    "  spaced  <tool_call></tool_call>  ",
    "a < b and c <tool_cal d",
    "Two\n\n<tool_call></tool_call>\n<tool_call></tool_call>",
    "naïve ✓ <function=react></function> ünïcode ✓",
    "It costs 5` <tool_call><function=react></function></tool_call> ok",
];

#[test]
fn live_text_is_always_the_start_of_the_recorded_text() {
    for text in CASES {
        let rec = recorded(text);
        for step in 1..=text.len() {
            let s = shown(text, step);
            assert!(rec.starts_with(&s), "{text:?} by {step}: {s:?} of {rec:?}");
            assert!(!s.contains("<tool_call>") || rec.contains("<tool_call>"));
        }
    }
}

#[test]
fn text_after_a_call_shows_while_the_reply_streams() {
    let text = "Hello <tool_call><function=react></function></tool_call> world, and more";
    assert_eq!(shown(text, 4), "Hello world, and more");
    // White space at the end waits: a call that ends the reply takes it.
    assert_eq!(shown("Hi there \n", 1), "Hi there");
    assert_eq!(shown("Hi <tool_call></tool_call>", 1), "Hi");
    assert_eq!(recorded("Hi <tool_call></tool_call>"), "Hi");
}

#[test]
fn live_text_stops_where_a_call_could_start() {
    let cases = [
        ("Hello <tool", "Hello"),
        ("Hello <tool_call><function=re", "Hello"),
        ("Hi <function", "Hi"),
        ("Use `<tool_call>` tags", "Use `<tool_call>` tags"),
        ("a < b", "a < b"),
        ("{\"na", ""),
        ("{\"arguments\": {", ""),
        ("  {", ""),
        ("```json\n{\"name\"", ""),
        ("```", ""),
        ("{\"city\": \"Oslo\"}", "{\"city\": \"Oslo\"}"),
        ("```rust\nfn x() {}", "```rust\nfn x() {}"),
        ("~~~\n<tool_call>", "~~~\n<tool_call>"),
    ];
    for (text, want) in cases {
        assert_eq!(shown(text, text.len()), want, "{text}");
    }
}

#[test]
fn code_shown_live_never_turns_into_a_call() {
    // A closing run that grows: ` then `` leaves the first one open.
    let steps = after_each(&["` <tool_call> `", "`", " x"]);
    assert!(
        steps.iter().all(|s| !s.contains("<tool_call>")),
        "{steps:?}"
    );
    let text = "` <tool_call> `` x";
    assert_eq!(text_calls(text, &names()).len(), 1);
    // A fence that grows past the opening's length does not close early.
    let steps = after_each(&["````\n<tool_call>\n```", "`\n", "more"]);
    assert_eq!(steps.concat(), "````\n<tool_call>\n````\nmore");
}

#[test]
fn a_long_reply_in_small_pieces_streams_in_time_with_its_length() {
    let mut text = String::new();
    while text.len() < 128 * 1024 {
        text.push_str("Some words, `code` and a < b; ");
    }
    text.push_str("<tool_call><function=react></function></tool_call> after");
    let started = std::time::Instant::now();
    let s = shown(&text, 4);
    let spent = started.elapsed();
    assert!(spent.as_millis() < 2_000, "{spent:?}");
    assert_eq!(s, recorded(&text));
    // All in one: no fence, no code span, no call; still linear.
    let plain = "x".repeat(128 * 1024);
    let started = std::time::Instant::now();
    assert_eq!(shown(&plain, 4), plain);
    assert!(started.elapsed().as_millis() < 2_000);
    // White space only, held to the end, is not looked at again and again.
    let blank = " ".repeat(128 * 1024) + "x";
    let started = std::time::Instant::now();
    assert_eq!(shown(&blank, 4), blank);
    assert!(started.elapsed().as_millis() < 2_000);
}
