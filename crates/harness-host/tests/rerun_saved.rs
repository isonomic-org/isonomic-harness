// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session whose replies were saved while they streamed re-runs from
//! its own log to the same log: each reply is paced so the loop saves it
//! at the same points, a failed attempt's text cut where its saves end.

use harness_core::future::Stream;
use harness_core::*;
use harness_host::rerun::{derive, first_difference, normalise, rerun};
use harness_host::*;
use harness_log::{ModelEvent, ModelStop};
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

type Item = Result<ModelEvent, ErrorInfo>;

/// A reply whose events come at their times, in ms after its first poll.
struct Paced {
    clock: Arc<ManualClock>,
    start: Option<Millis>,
    parts: VecDeque<(u64, Item)>,
}

impl Stream for Paced {
    type Item = Item;
    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Item>> {
        let me = self.get_mut();
        let now = me.clock.now_ms();
        let start = *me.start.get_or_insert(now);
        match me.parts.front() {
            Some((ms, _)) if now < start + ms => Poll::Pending,
            _ => Poll::Ready(me.parts.pop_front().map(|(_, e)| e)),
        }
    }
}

fn text(t: &str) -> Item {
    Ok(ModelEvent::Text(t.into()))
}

fn end() -> Item {
    Ok(scripted::done(ModelStop::End))
}

fn paced(m: &MemoryHost, parts: Vec<(u64, Item)>) {
    let clock = m.clock.clone();
    let parts = parts.into();
    let reply = Paced {
        clock,
        start: None,
        parts,
    };
    m.model
        .push_on(scripted::REPLY, scripted::Reply::Stream(Box::pin(reply)));
}

/// Send `say`, let the clock run a minute, and re-run the log.
fn run_and_rerun(m: &MemoryHost, say: &str) -> Vec<SessionEvent> {
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let input = Input {
        content: vec![Block::text(say)],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, input)).unwrap();
    for _ in 0..60 {
        m.advance(500);
    }
    m.run();
    let logged = m.log(&s);
    let produced = rerun(derive(&logged).expect("derives")).expect("re-runs");
    let diff = first_difference(&normalise(&logged), &normalise(&produced));
    assert_eq!(diff, None);
    logged
}

fn saves(log: &[SessionEvent]) -> usize {
    let saved = |e: &&SessionEvent| matches!(e.event, Event::AssistantPartial(_));
    log.iter().filter(saved).count()
}

#[test]
fn a_long_reply_saved_as_it_streamed_re_runs_to_the_same_saves() {
    let m = MemoryHost::with(memory_config());
    let parts = [
        (0, "1, 2, 3, "),
        (1_500, "4, 5, 6, "),
        (3_000, "7, 8, 9, "),
        (4_500, "10, 11, "),
        (7_000, "12, 13, "),
        (9_000, "14."),
    ];
    let mut parts: Vec<_> = parts.into_iter().map(|(ms, t)| (ms, text(t))).collect();
    parts.push((9_000, end()));
    paced(&m, parts);
    let log = run_and_rerun(&m, "Count");
    assert_eq!(saves(&log), 2);
}

#[test]
fn a_saved_reply_with_a_call_written_as_text_re_runs_to_the_same_log() {
    let m = MemoryHost::with(memory_config());
    let parts = [
        (0, "Let me check. "),
        (1_000, "<tool_call><function=now>"),
        (3_200, "</function></tool_call>"),
        (4_000, " One moment, "),
        (7_200, "please."),
    ];
    let mut parts: Vec<_> = parts.into_iter().map(|(ms, t)| (ms, text(t))).collect();
    parts.push((7_200, end()));
    paced(&m, parts);
    m.model.text("It is noon.");
    let log = run_and_rerun(&m, "What time is it?");
    assert_eq!(saves(&log), 2);
}

#[test]
fn an_attempt_saved_mid_block_then_retried_re_runs_to_the_same_saves() {
    let m = MemoryHost::with(memory_config());
    let busy = Err(ErrorInfo::transient("model.overloaded", "Busy, try again."));
    let first = vec![
        (0, text("Alpha béta ")),
        (1_500, text("gamma délta ")),
        (3_000, text("épsilon ")),
        (4_000, text("zéta")),
        (4_200, busy),
    ];
    paced(&m, first);
    let mut second = vec![(0, text("Again: one two ")), (2_000, text("thrée "))];
    second.extend([(3_500, text("four.")), (3_500, end())]);
    paced(&m, second);
    let log = run_and_rerun(&m, "Spell it");
    assert_eq!(saves(&log), 2);
    let attempt = log.iter().find_map(|e| match &e.event {
        Event::Attempt(a) => Some(a.content.clone()),
        _ => None,
    });
    // The save ends inside the attempt's one block.
    let whole = Block::text("Alpha béta gamma délta épsilon zéta");
    assert_eq!(attempt, Some(vec![whole]));
}
