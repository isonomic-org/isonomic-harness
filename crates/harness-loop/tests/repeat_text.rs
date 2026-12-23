// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Repeated text: a reply that loops while it streams is stopped and cut,
//! and text that only looks alike (code, tables, spread out) is not.

mod common;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::repeat_text::Watch;
use harness_loop::*;

const SENTENCE: &str = "I will check the file now. ";

fn cancels(outs: &[Output]) -> usize {
    let n = outs
        .iter()
        .filter(|o| matches!(o, Output::CancelRequest(_)));
    n.count()
}

/// Streams `text` through a watch in pieces of 1 to 40 characters;
/// `Some(n)` when it found a loop.
fn watch(text: &str, seed: u64) -> Option<usize> {
    let mut w = Watch::default();
    let mut r = seed;
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        r = r
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let n = 1 + ((r >> 33) % 40) as usize;
        let piece: String = chars[at..(at + n).min(chars.len())].iter().collect();
        at += n;
        if let Some(cut) = w.push(&piece) {
            return Some(cut);
        }
    }
    None
}

// T-RUN-23-1
#[test]
fn repeated_sentence_stops_stream() {
    let mut d = Driver::new(vec![]);
    d.user("Check the file.");
    let step = d.step();
    for _ in 0..20 {
        if !d.s.running() {
            break;
        }
        d.model(ModelEvent::Text(SENTENCE.into()));
    }
    assert_eq!(cancels(&d.outs), 1, "the request is cancelled");
    assert!(d.outs.contains(&Output::CancelRequest(step)));
    let assistant = d.last_of(|e| match e {
        Event::Assistant(a) => Some(a.clone()),
        _ => None,
    });
    let assistant = assistant.expect("the reply is written");
    assert_eq!(assistant.content, vec![Block::text(SENTENCE.repeat(2))]);
    assert_eq!(assistant.stop, StopReason::Cancelled);
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    let end = end.expect("the turn ended");
    assert_eq!(end.stop, TurnStop::Failed);
    let err = end.error.expect("an error");
    assert_eq!(err.code, runtime::errors::LOOP_REPEATED_TEXT);
    assert_eq!(err.message, runtime::REPEATED_TEXT);
    // RUN-23: such a reply is not continued.
    let outs = d.send(Input::Continue);
    let why = "The reply was stopped because it repeated itself.";
    assert_eq!(
        outs,
        [Output::Refused(Refusal::ContinueRefused(why.into()))]
    );
    d.check();
}

// T-RUN-23-2
#[test]
fn code_block_repetition_is_allowed() {
    let mut d = Driver::new(vec![]);
    d.user("Print the table.");
    d.model(ModelEvent::Text("Here it is:\n```\n".into()));
    let line = format!(
        "{}\n",
        "x = compute(1, 2, 3); y = compute(4, 5, 6); print(x, y) # ok"
    );
    assert_eq!(line.len(), 61, "60 characters and the newline");
    for _ in 0..40 {
        d.model(ModelEvent::Text(line.clone()));
    }
    d.model(ModelEvent::Text("```\nDone.".into()));
    d.done(ModelStop::End);
    assert_eq!(cancels(&d.outs), 0);
    d.check();
}

// T-RUN-23-3
#[test]
fn non_repeating_text_never_stops() {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz      ,.";
    for seed in 1..=200u64 {
        let mut r = seed;
        let text: String = (0..10_000)
            .map(|_| {
                r = r
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                LETTERS[((r >> 33) % LETTERS.len() as u64) as usize] as char
            })
            .collect();
        let mut seen = std::collections::BTreeMap::new();
        for at in 0..text.len() - 50 {
            *seen.entry(&text[at..at + 50]).or_insert(0) += 1;
        }
        assert!(seen.values().all(|n| *n <= 3), "seed {seed}");
        assert_eq!(watch(&text, seed), None, "seed {seed}");
    }
}

// RUN-23
#[test]
fn tables_and_spread_text_are_not_stopped() {
    // Thirty rows sharing a long cell.
    let cell = "the same long cell text that every row of it shares";
    let rows: String = (0..30).map(|i| format!("| {i} | {cell} |\n")).collect();
    assert_eq!(watch(&rows, 1), None);
    // Ten occurrences of a sentence spread over 4,000 characters.
    let filler = |i: usize| -> String {
        let mut r = i as u64 + 1;
        let letter = |_| {
            r = r
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (b'a' + ((r >> 33) % 26) as u8) as char
        };
        (0..400).map(letter).collect()
    };
    let spread: String = (0..10)
        .map(|i| format!("{} {}", SENTENCE.repeat(2), filler(i)))
        .collect();
    assert_eq!(watch(&spread, 2), None);
    // Forty equal list items: each restarts the tracking.
    let items = format!("- {}\n", SENTENCE.repeat(2)).repeat(40);
    assert_eq!(watch(&items, 3), None);
    // Lines drawn with one mark.
    for mark in ["-", "=", "_", ".", " "] {
        assert_eq!(watch(&format!("a\n{}\nb", mark.repeat(120)), 5), None);
    }
    // The sentence alone loops, and is cut after two copies.
    let cut = watch(&SENTENCE.repeat(20), 4).expect("a loop");
    assert_eq!(cut, 2 * SENTENCE.len());
}
