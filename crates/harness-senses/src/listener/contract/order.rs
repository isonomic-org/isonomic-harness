// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The order of what a capture hears: one `Ended`, last; a source's
//! finals in order and apart; no final inside a gap; `Ready` first; and
//! nothing from before the start.

use super::*;

/// The promises a whole stream keeps, `Ended` included: one `Ended`,
/// last; the finals of a source in order of `end_ms` and not overlapping;
/// no final overlapping a `Gap` or `Lost` of its source. The error is the
/// broken promise's message.
pub fn check(items: &[Heard]) -> Result<(), String> {
    let ends = items.iter().filter(|h| matches!(h, Heard::Ended(_)));
    match (ends.count(), items.last()) {
        (0, _) => return Err("missing Ended".into()),
        (1, Some(Heard::Ended(_))) => {}
        _ => return Err("item after Ended".into()),
    }
    let all = finals(items);
    for source in [Source::Mic, Source::System] {
        let mine: Vec<&HeardSegment> = all.iter().filter(|f| f.source == source).collect();
        for pair in mine.windows(2) {
            if pair[1].start_ms < pair[0].end_ms || pair[1].end_ms < pair[0].end_ms {
                return Err(format!("finals out of order: {pair:?}"));
            }
        }
    }
    for (source, at, ms) in items.iter().filter_map(gap) {
        let inside =
            |f: &&HeardSegment| f.source == source && f.start_ms < at + ms && at < f.end_ms;
        if let Some(f) = all.iter().find(inside) {
            return Err(format!("final inside a gap: {f:?} in {at}+{ms}"));
        }
    }
    Ok(())
}

/// A gap or lost sound: its source, start and length.
fn gap(h: &Heard) -> Option<(Source, u64, u64)> {
    match h {
        Heard::Gap {
            source, at_ms, ms, ..
        } => Some((*source, *at_ms, *ms)),
        Heard::Lost { source, at_ms, ms } => Some((*source, *at_ms, *ms)),
        _ => None,
    }
}

fn checked(items: &[Heard]) {
    if let Err(why) = check(items) {
        panic!("{why}");
    }
}

pub(super) fn ended_is_last_and_single<B: Bench>(b: &B, l: &B::Listener) {
    let mut stream = start(b, l);
    b.say(l, Source::Mic, "alpha", 900);
    let items = stop_all(b, l, &mut stream);
    checked(&items);
    assert_eq!(ended(&items), EndReason::Stopped);
    assert_eq!(l.busy(), None, "free once it ended");
}

pub(super) fn finals_in_order<B: Bench>(b: &B, l: &B::Listener) {
    let mut stream = start(b, l);
    for word in ["alpha", "bravo", "charlie"] {
        b.say(l, Source::Mic, word, 900);
        b.pass(l, 600);
    }
    let items = stop_all(b, l, &mut stream);
    checked(&items);
    let heard: String = finals(&items).iter().map(|f| f.text.clone()).collect();
    let at = |w: &str| heard.find(w).unwrap_or_else(|| panic!("{w} was not heard"));
    assert!(
        at("alpha") < at("bravo") && at("bravo") < at("charlie"),
        "finals out of order"
    );
}

/// Pause and resume where the listener can, else lose the microphone:
/// either leaves a gap.
fn a_gap<B: Bench>(b: &B, l: &B::Listener) {
    let (s, c) = ids();
    match b.wait(l.pause(&s, &c)) {
        Ok(()) => {
            b.pass(l, 2_000);
            b.wait(l.resume(&s, &c)).expect("a paused capture resumes");
        }
        Err(_) => b.unplug(l, 400),
    }
}

fn meeting(session: &str, sources: Vec<Source>, l: &impl Listener) -> ListenSpec {
    ListenSpec {
        kind: CaptureKind::Meeting,
        sources,
        tail_ms: (0, 0),
        ..served(l, session, "cap_0001")
    }
}

pub(super) fn gaps_apart<B: Bench>(b: &B, l: &B::Listener) {
    let mut stream = start_spec(b, l, meeting("ses_a", vec![Source::Mic], l));
    b.say(l, Source::Mic, "before", 900);
    a_gap(b, l);
    b.say(l, Source::Mic, "after", 900);
    let items = stop_all(b, l, &mut stream);
    checked(&items);
}

pub(super) fn after_a_gap<B: Bench>(b: &B, l: &B::Listener) {
    let mut stream = start_spec(b, l, meeting("ses_a", vec![Source::Mic], l));
    b.say(l, Source::Mic, "before", 900);
    a_gap(b, l);
    b.say(l, Source::Mic, "after", 900);
    let items = stop_all(b, l, &mut stream);
    checked(&items);
    let place = |pick: &dyn Fn(&Heard) -> bool| items.iter().position(pick);
    let last_gap = items.iter().rposition(|h| gap(h).is_some()).expect("a gap");
    let (_, at, ms) = gap(&items[last_gap]).expect("a gap");
    let after = |h: &Heard| matches!(h, Heard::Final(f) if f.text.contains("after"));
    let i = place(&after).expect("what was said after the gap is heard");
    assert!(
        i > last_gap,
        "finals out of order: a final said after a gap came before it"
    );
    let Heard::Final(f) = &items[i] else {
        unreachable!()
    };
    assert!(
        f.start_ms >= at + ms,
        "final inside a gap: {f:?} in {at}+{ms}"
    );
}

pub(super) fn ready_first<B: Bench>(b: &B, l: &B::Listener) {
    let mut stream = start(b, l);
    b.say(l, Source::Mic, "alpha", 900);
    let items = stop_all(b, l, &mut stream);
    let source = |h: &Heard| match h {
        Heard::Ready { source, .. } => Some((*source, true)),
        Heard::Level { source, .. } | Heard::Partial { source, .. } => Some((*source, false)),
        Heard::Final(f) => Some((f.source, false)),
        _ => None,
    };
    let mut ready = Vec::new();
    for (s, is_ready) in items.iter().filter_map(source) {
        match is_ready {
            true => ready.push(s),
            false => assert!(ready.contains(&s), "an item of {s:?} before its Ready"),
        }
    }
    assert!(ready.contains(&Source::Mic), "no Ready of the microphone");
}

pub(super) fn nothing_before<B: Bench>(b: &B, l: &B::Listener) {
    b.say(l, Source::Mic, "early", 900);
    let mut stream = start(b, l);
    b.say(l, Source::Mic, "late", 900);
    let items = stop_all(b, l, &mut stream);
    let early = finals(&items)
        .into_iter()
        .find(|f| f.text.contains("early"));
    assert!(early.is_none(), "item before start: {early:?}");
}

pub(super) fn device_loss<B: Bench>(b: &B, l: &B::Listener) {
    let mut stream = start(b, l);
    b.say(l, Source::Mic, "before", 900);
    b.unplug(l, 400);
    b.say(l, Source::Mic, "after", 900);
    let items = stop_all(b, l, &mut stream);
    checked(&items);
    assert_eq!(ended(&items), EndReason::Stopped, "a lost device is no end");
    let heard: Vec<String> = finals(&items).into_iter().map(|f| f.text).collect();
    assert!(
        heard.iter().any(|t| t.contains("after")),
        "heard again: {heard:?}"
    );
}

pub(super) fn two_sources<B: Bench>(b: &B, l: &B::Listener) {
    if l.status().system_audio.is_none() {
        let mut stream = start(b, l);
        return drop(stop_all(b, l, &mut stream));
    }
    let both = meeting("ses_a", vec![Source::Mic, Source::System], l);
    let mut stream = start_spec(b, l, both);
    b.say(l, Source::Mic, "alpha", 900);
    b.say(l, Source::System, "bravo", 900);
    let items = stop_all(b, l, &mut stream);
    checked(&items);
    for f in finals(&items) {
        let wrong = match f.source {
            Source::Mic => f.text.contains("bravo"),
            Source::System => f.text.contains("alpha"),
        };
        assert!(!wrong, "a source heard the other: {f:?}");
    }
}
