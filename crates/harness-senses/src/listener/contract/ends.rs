// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a capture starts and ends: a failed start leaves nothing, a start
//! waits for its model, one capture at a time, a stop drains, a cancel
//! drops, pause and resume keep the scope, and `forget` cancels.

use super::*;
use harness_core::senses::errors;

pub(super) fn failed_start<B: Bench>(b: &B, l: &B::Listener) {
    let served = l.roles();
    for role in [SpeechRole::Accurate, SpeechRole::Fast, SpeechRole::Wide] {
        if served.iter().any(|r| r.role == role) {
            continue;
        }
        let mut f = l.start(ListenSpec {
            role,
            ..spec("ses_a", "cap_0001")
        });
        let got = drive(b, l, &mut f, 30_000).expect("a start must answer");
        let code = got.0.err().map(|e| e.code);
        assert_eq!(code, Some(errors::SPEECH_NO_MODEL), "{role:?}");
        assert_eq!(l.busy(), None, "a failed start leaves nothing running");
    }
    // A dropped stream frees the device too.
    let mut stream = start(b, l);
    first(b, l, &mut stream);
    drop(stream);
    assert_eq!(l.busy(), None, "a dropped stream must free the device");
    let mut again = start(b, l);
    let (s, c) = ids();
    b.wait(l.cancel(&s, &c));
    cancelled(b, l, &mut again);
}

pub(super) fn load<B: Bench>(b: &B, l: &B::Listener) {
    let roles = l.roles();
    assert!(!roles.is_empty(), "no role is served");
    for info in roles {
        let mut f = l.start(ListenSpec {
            role: info.role,
            ..spec("ses_a", "cap_0001")
        });
        let got = drive(b, l, &mut f, 30_000).expect("a start must answer once loaded");
        let mut stream = match got.0 {
            Ok(stream) => stream,
            Err(e) => {
                let one = [errors::SPEECH_NO_MODEL, errors::SPEECH_MEMORY];
                assert!(one.contains(&e.code), "{:?}: {}", info.role, e.code);
                assert_eq!(l.busy(), None, "a failed start leaves nothing running");
                continue;
            }
        };
        let (s, c) = ids();
        b.wait(l.cancel(&s, &c));
        cancelled(b, l, &mut stream);
    }
}

pub(super) fn busy<B: Bench>(b: &B, l: &B::Listener) {
    let (s, c) = ids();
    let mut stream = start(b, l);
    assert_eq!(l.busy(), Some((s.clone(), c.clone())));
    let mut f = l.start(served(l, "ses_b", "cap_0001"));
    match drive(b, l, &mut f, 30_000).expect("a start must answer").0 {
        Err(e) => assert_eq!(e.code, errors::CAPTURE_BUSY, "second start not busy"),
        Ok(_) => panic!("second start not busy"),
    }
    drop(f);
    // The first goes on as if nothing had happened, and a stop or a
    // cancel of another capture leaves it alone.
    let (s2, c2) = (SessionId::from("ses_b"), CaptureId::from("cap_0002"));
    for (session, capture) in [(&s2, &c), (&s, &c2)] {
        b.wait(l.stop(session, capture));
        b.wait(l.cancel(session, capture));
    }
    b.wait(l.forget(&[s2]));
    assert_eq!(l.busy(), Some((s, c)));
    first(b, l, &mut stream);
    let items = stop_all(b, l, &mut stream);
    let left = b.finals().len() - 1;
    assert_eq!(
        (finals(&items).len(), ended(&items)),
        (left, EndReason::Stopped)
    );
}

pub(super) fn drain<B: Bench>(b: &B, l: &B::Listener) {
    let (s, c) = ids();
    let mut stream = start(b, l);
    let mut all = vec![first(b, l, &mut stream)];
    let mut stop = l.stop(&s, &c);
    let (_, stopping) = drive(b, l, &mut stop, DRAIN_MS).expect("a stop must answer");
    drop(stop);
    let (items, took) = rest_in(b, l, &mut stream, DRAIN_MS - stopping);
    assert!(stopping + took < DRAIN_MS, "the drain took too long");
    assert_eq!(ended(&items), EndReason::Stopped);
    let more = finals(&items);
    assert!(!more.is_empty(), "a stop still gives what it owes");
    all.extend(more);
    let words = b.finals();
    assert!(words.len() >= 2, "the bench says at least two stretches");
    let heard: Vec<&str> = all.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(
        heard.len(),
        words.len(),
        "stop loses nothing said: {heard:?}"
    );
    for (text, word) in heard.iter().zip(&words) {
        assert!(text.contains(word.as_str()), "{text:?} lacks {word:?}");
    }
    for pair in all.windows(2) {
        assert!(pair[0].end_ms <= pair[1].end_ms, "finals out of order");
    }
    assert_eq!(l.busy(), None, "free once it ended");
}

pub(super) fn stop_twice<B: Bench>(b: &B, l: &B::Listener) {
    let (s, c) = ids();
    let mut stream = start(b, l);
    b.wait(l.stop(&s, &c));
    b.wait(l.stop(&s, &c));
    assert_eq!(l.busy(), Some((s, c)), "its `Ended` is not read yet");
    let mut f = l.start(served(l, "ses_b", "cap_0001"));
    let again = drive(b, l, &mut f, 30_000).expect("a start must answer").0;
    assert_eq!(again.err().map(|e| e.code), Some(errors::CAPTURE_BUSY));
    drop(f);
    let items = rest(b, l, &mut stream, DRAIN_MS);
    assert_eq!(ended(&items), EndReason::Stopped);
    assert_eq!(l.busy(), None, "free once it ended");
}

/// The rest after a cancel: no final, and `Ended(Cancelled)` within 200
/// ms.
fn cancelled<B: Bench>(b: &B, l: &B::Listener, stream: &mut Heards) {
    let (items, took) = rest_in(b, l, stream, DRAIN_MS);
    let after = finals(&items);
    assert!(after.is_empty(), "final after cancel: {after:?}");
    assert_eq!(ended(&items), EndReason::Cancelled);
    assert!(took <= 200, "a cancel took {took} ms to end");
}

pub(super) fn cancel<B: Bench>(b: &B, l: &B::Listener) {
    let (s, c) = ids();
    let mut stream = start(b, l);
    first(b, l, &mut stream);
    b.wait(l.cancel(&s, &c));
    cancelled(b, l, &mut stream);
}

pub(super) fn cancel_draining<B: Bench>(b: &B, l: &B::Listener) {
    let (s, c) = ids();
    let mut stream = start(b, l);
    first(b, l, &mut stream);
    b.wait(l.stop(&s, &c));
    b.wait(l.cancel(&s, &c));
    cancelled(b, l, &mut stream);
    // `forget` cancels a stopping capture too.
    let mut stream = start(b, l);
    first(b, l, &mut stream);
    b.wait(l.stop(&s, &c));
    b.wait(l.forget(&[s]));
    cancelled(b, l, &mut stream);
}

pub(super) fn pause<B: Bench>(b: &B, l: &B::Listener) {
    let (s, c) = ids();
    let system = l.status().system_audio.is_some();
    let sources = match system {
        true => vec![Source::Mic, Source::System],
        false => vec![Source::Mic],
    };
    let call = ListenSpec {
        kind: CaptureKind::Meeting,
        sources: sources.clone(),
        scope: SystemScope::App("com.example.call".into()),
        tail_ms: (0, 0),
        ..served(l, "ses_a", "cap_0001")
    };
    let mut stream = start_spec(b, l, call);
    b.say(l, Source::Mic, "before", 900);
    match b.wait(l.pause(&s, &c)) {
        Err(e) => assert_eq!(e.code, errors::SENSES_UNSUPPORTED, "pause: {e}"),
        Ok(()) => {
            b.wait(l.pause(&s, &c)).expect("paused already is no error");
            b.pass(l, 1_000);
            b.wait(l.resume(&s, &c)).expect("a paused capture resumes");
        }
    }
    let last = *sources.last().expect("a source");
    b.say(l, last, "after", 900);
    let items = stop_all(b, l, &mut stream);
    super::order::check(&items).unwrap_or_else(|why| panic!("{why}"));
    let source = |h: &Heard| match h {
        Heard::Final(f) => Some(f.source),
        Heard::Gap { source, .. } | Heard::Lost { source, .. } => Some(*source),
        Heard::Ready { source, .. } | Heard::Level { source, .. } => Some(*source),
        _ => None,
    };
    let outside = items
        .iter()
        .filter_map(source)
        .find(|s| !sources.contains(s));
    assert_eq!(outside, None, "a source outside the capture's scope");
    assert_eq!(ended(&items), EndReason::Stopped);
}

pub(super) fn forget<B: Bench>(b: &B, l: &B::Listener) {
    let (s, _) = ids();
    let mut stream = start(b, l);
    b.wait(l.forget(&[s]));
    cancelled(b, l, &mut stream);
    assert_eq!(l.busy(), None);
}
