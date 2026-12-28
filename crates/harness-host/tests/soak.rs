// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A long session under the seeded fault mix: every turn ends, every call
//! has one result, and every request the model saw is the one its log
//! rebuilds and is well formed.

use harness_core::*;
use harness_host::scripted::{REPLY, TITLE};
use harness_host::*;
use harness_log::check::check_request;
use harness_log::request_for;
use std::collections::BTreeMap;

/// Reply steps the soak runs.
const STEPS: usize = 500;

/// The test preset with a five second hang time and no summaries, so
/// every request is a reply or the title.
fn preset() -> String {
    let (text, _) = harness_preset::builtin("test").unwrap();
    let out = text
        .replace("id = \"test\"", "id = \"soak\"")
        .replace("hang_ms = 10000", "hang_ms = 5000")
        .replace("summaries = \"profile\"", "summaries = \"off\"");
    assert!(out.contains("hang_ms = 5000") && out.contains("summaries = \"off\""));
    out
}

fn count(log: &[SessionEvent], f: impl Fn(&Event) -> bool) -> usize {
    log.iter().filter(|e| f(&e.event)).count()
}

fn reply_steps(log: &[SessionEvent]) -> usize {
    count(
        log,
        |e| matches!(e, Event::StepStart(s) if s.purpose == Purpose::Reply),
    )
}

fn turn_open(log: &[SessionEvent]) -> bool {
    let starts = count(log, |e| matches!(e, Event::TurnStart(_)));
    starts > count(log, |e| matches!(e, Event::TurnEnd(_)))
}

/// Queue entry `i` of the soak: a fault of the mix, or a plain reply. A
/// turn may use more entries than were queued before it; its next request
/// then fails as strict mode says and the turn ends failed.
fn queue(model: &ScriptedModel, i: usize, entry: Option<ModelFault>) {
    match entry {
        Some(fault) => model.fault(fault),
        None if i % 4 == 0 => model.calls(&[("now", "{}")]),
        None => model.text("ok"),
    }
}

#[test]
fn soak_500_steps_under_the_fault_mix() {
    let m = MemoryHost::new();
    m.model.strict();
    m.model.text_on(TITLE, "Soak");
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&a, preset())).unwrap();
    let opts = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(&a, &PresetId::from("soak"), opts))
        .unwrap();
    let mut entries = mix(42, STEPS).into_iter();
    let mut queued = 0;
    let mut sends = 0;
    while reply_steps(&m.log(&s)) < STEPS {
        sends += 1;
        assert!(sends <= 4 * STEPS, "the soak makes no progress");
        while m.model.left(REPLY) < 4 {
            queue(&m.model, queued, entries.next().flatten());
            queued += 1;
        }
        let input = Input {
            content: vec![Block::text(format!("Go {sends}."))],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        m.block_on(m.host.send(&a, &s, input)).unwrap();
        for _ in 0..40 {
            if !turn_open(&m.log(&s)) {
                break;
            }
            m.advance(1000);
        }
    }
    let log = m.log(&s);

    // Every turn ended once.
    let mut turns: BTreeMap<TurnId, (usize, usize)> = BTreeMap::new();
    for e in &log {
        let Some(t) = &e.turn else { continue };
        let n = turns.entry(t.clone()).or_default();
        match &e.event {
            Event::TurnStart(_) => n.0 += 1,
            Event::TurnEnd(_) => n.1 += 1,
            _ => {}
        }
    }
    for (t, n) in &turns {
        assert_eq!(*n, (1, 1), "turn {t}");
    }
    // Every call has one result.
    let mut calls: BTreeMap<CallId, usize> = BTreeMap::new();
    for e in &log {
        match &e.event {
            Event::ToolCall(c) => calls.entry(c.call.clone()).or_default(),
            Event::ToolResult(r) => {
                let n = calls.get_mut(&r.call).expect("a result after its call");
                *n += 1;
                continue;
            }
            _ => continue,
        };
    }
    assert!(calls.values().all(|n| *n == 1), "{calls:?}");
    assert!(!calls.is_empty());

    // Every request seen is its step's rebuilt request, as often as the
    // step asked: once per attempt, and once more for the reply it took.
    let mut expected: BTreeMap<String, usize> = BTreeMap::new();
    for e in &log {
        let (Event::StepStart(_), Some(step)) = (&e.event, &e.step) else {
            continue;
        };
        let request = request_for(&log, step).unwrap();
        let of_step = |e: &&SessionEvent| e.step.as_ref() == Some(step);
        let tries = log.iter().filter(of_step).filter(|e| {
            matches!(e.event, Event::Attempt(_)) || matches!(e.event, Event::Assistant(_))
        });
        *expected.entry(request.digest()).or_default() += tries.count();
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for x in m.model.seen() {
        let found = check_request(&x.request, false);
        assert!(found.is_empty(), "{}: {found:?}", x.lane);
        *seen.entry(x.request.digest()).or_default() += 1;
    }
    assert_eq!(seen, expected);
    assert!(m.model.lanes().iter().any(|l| l == TITLE));

    // The mix reached the loop: each failing fault left its attempt.
    let codes: std::collections::BTreeSet<&str> = log
        .iter()
        .filter_map(|e| match &e.event {
            Event::Attempt(t) => t.error.as_ref().map(|e| e.code.as_str()),
            _ => None,
        })
        .collect();
    for code in [
        "model.unreachable",
        "model.stream_closed",
        "model.ended",
        "model.timeout",
        "model.rate_limited",
        "model.server_error",
        "context.overflow",
    ] {
        assert!(codes.contains(code), "{code}: {codes:?}");
    }
}
