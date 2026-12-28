// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Context reports on a session's live channel, and the latest one kept
//! for `context_report`.

use harness_core::*;
use harness_host::*;
use harness_loop::{ContextKind, ContextReport};

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

/// A turn of three reply steps with one compaction, read by a subscriber:
/// one report per request, one for the compaction, each before what its
/// step streams.
#[test]
fn subscriber_gets_one_report_per_step() {
    let mut cfg = memory_config();
    cfg.subscriber_queue = 4_096;
    let m = MemoryHost::with(cfg);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let test = PresetId::from("test");
    let made = m.host.create_session(&a, &test, CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let latest = || m.block_on(m.host.context_report(&a, &s)).unwrap();
    assert_eq!(latest(), None, "no step yet");
    // Two turns with long replies, near the budget of 2,000 tokens.
    for i in 0..2 {
        let words = (0..260).map(|n| format!("w{} ", (n + 300 * i) * 7_919 % 10_007));
        m.model.text(&words.collect::<String>());
        m.block_on(m.host.send(&a, &s, say("Go on."))).unwrap();
        m.run();
    }
    let from = m.log(&s).len() as u64;
    let mut sub = m.block_on(m.host.subscribe(&a, &s, from)).unwrap();
    m.model
        .text_on(scripted::SUMMARY, "Goal: words. Done: some.");
    m.model.calls(&[("now", "{}")]);
    m.model.calls(&[("todo", "{}")]);
    m.model.text("All done.");
    m.block_on(m.host.send(&a, &s, say(&"word ".repeat(500))))
        .unwrap();
    m.run();
    let log = m.log(&s);
    let total = log.len() as u64;
    let mut reports: Vec<ContextReport> = Vec::new();
    let mut streamed: Vec<StepId> = Vec::new();
    while sub.last_seq() < total {
        match m.block_on(sub.next_update()).unwrap() {
            Update::Context(r) => {
                if let (ContextKind::Step, Some(step)) = (r.kind, &r.step) {
                    assert!(!streamed.contains(step), "after its deltas");
                    let started = log.iter().find(|e| {
                        e.step.as_ref() == Some(step) && matches!(e.event, Event::StepStart(_))
                    });
                    assert!(started.unwrap().seq <= sub.last_seq(), "before its step");
                }
                reports.push(r);
            }
            Update::Delta(d) => streamed.push(d.step),
            Update::Event(_)
            | Update::Capture(_)
            | Update::Speech(_)
            | Update::Output(_)
            | Update::ChildProgress(_) => {}
        }
    }
    let purpose = |r: &ContextReport| {
        log.iter().find_map(|e| match &e.event {
            Event::StepStart(x) if e.step == r.step => Some(x.purpose.clone()),
            _ => None,
        })
    };
    let count = |kind: ContextKind, of: Option<Purpose>| {
        let same = |r: &&ContextReport| r.kind == kind && purpose(r) == of;
        reports.iter().filter(same).count()
    };
    assert_eq!(count(ContextKind::Step, Some(Purpose::Reply)), 3);
    assert_eq!(count(ContextKind::Step, Some(Purpose::Summary)), 1);
    assert_eq!(count(ContextKind::Reply, Some(Purpose::Reply)), 3);
    assert_eq!(count(ContextKind::Compaction, None), 1);
    assert_eq!(reports.len(), 8, "{reports:#?}");
    assert_eq!(latest().as_ref(), reports.last());
    // Another app's session is not there to read.
    let other = m.caller(&m.app_token("notes", AppKind::FirstParty));
    let theirs = m.block_on(m.host.context_report(&other, &s));
    assert_eq!(theirs, Err(HostError::NotFound));
}

/// The queue read by `deltas` alone gives no report.
#[test]
fn deltas_leave_reports_out() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let test = PresetId::from("test");
    let made = m.host.create_session(&a, &test, CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let mut sub = m.block_on(m.host.subscribe(&a, &s, 0)).unwrap();
    m.model.text("Hello there.");
    m.block_on(m.host.send(&a, &s, say("Hi."))).unwrap();
    m.run();
    let text: String = sub.deltas().into_iter().map(|d| d.text).collect();
    assert!(text.starts_with("Hello there."), "{text}");
}
