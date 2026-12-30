// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The cases dictation adds: no tail after a cancel, a stop's tail within
//! its bounds, a silent microphone reported lost for the whole capture,
//! and a fixed language kept.

use super::{ended, finals, first, ids, rest, served, start, start_spec, stop_all};
use super::{Bench, EndReason, Heard, ListenSpec, Listener, DRAIN_MS};
use crate::transcript::Source;

/// Speech the bench says goes on past the stop.
const PAST_MS: u64 = 5_000;

fn has(items: &[Heard], word: &str) -> bool {
    finals(items).iter().any(|s| s.text.contains(word))
}

pub(super) fn cancel_no_tail<B: Bench>(b: &B, l: &B::Listener) {
    let word = b.speech_after_stop(l, PAST_MS);
    let (s, c) = ids();
    let mut stream = start(b, l);
    first(b, l, &mut stream);
    b.wait(l.cancel(&s, &c));
    let items = rest(b, l, &mut stream, DRAIN_MS);
    assert!(
        !has(&items, &word),
        "final after cancel: the tail was heard"
    );
    assert_eq!(ended(&items), EndReason::Cancelled);
}

pub(super) fn stop_tail<B: Bench>(b: &B, l: &B::Listener) {
    let word = b.speech_after_stop(l, PAST_MS);
    let spec = served(l, "ses_a", "cap_0001");
    let longest = u64::from(spec.tail_ms.1);
    let mut stream = start_spec(b, l, spec);
    first(b, l, &mut stream);
    let items = stop_all(b, l, &mut stream);
    let tail: Vec<_> = finals(&items)
        .into_iter()
        .filter(|s| s.text.contains(&word))
        .collect();
    assert!(!tail.is_empty(), "the tail after the stop was not heard");
    for s in tail {
        let ms = s.end_ms - s.start_ms;
        assert!(ms <= longest, "tail of {ms} ms past the bound {longest}");
    }
    assert_eq!(ended(&items), EndReason::Stopped);
}

pub(super) fn silent_mic<B: Bench>(b: &B, l: &B::Listener) {
    const LISTEN_MS: u64 = 3_000;
    b.silence(l, LISTEN_MS);
    let mut stream = start(b, l);
    b.pass(l, LISTEN_MS);
    let items = stop_all(b, l, &mut stream);
    assert!(
        finals(&items).is_empty(),
        "a silent microphone gave a final"
    );
    let lost: u64 = items
        .iter()
        .filter_map(|h| match h {
            Heard::Lost {
                source: Source::Mic,
                ms,
                ..
            } => Some(*ms),
            _ => None,
        })
        .sum();
    assert!(
        lost + 100 >= LISTEN_MS,
        "silent microphone not lost for the whole capture: {lost} ms"
    );
    assert_eq!(ended(&items), EndReason::Stopped);
}

pub(super) fn fixed_language<B: Bench>(b: &B, l: &B::Listener) {
    let spec = ListenSpec {
        language: Some("de".into()),
        ..served(l, "ses_a", "cap_0001")
    };
    let mut stream = start_spec(b, l, spec);
    let items = stop_all(b, l, &mut stream);
    for s in finals(&items) {
        let language = s.language.as_deref().unwrap_or("de");
        assert!(language == "de", "final in another language: {language}");
    }
}
