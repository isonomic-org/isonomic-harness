// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen in the loop: the part in the context text and not in the
//! record, its two-line form, its flags, and the screen watch as a
//! capture that writes only its start and end.

mod common;
use common::*;
use harness_core::capture::*;
use harness_core::screen::{ScreenNote, SCREEN_HEADER};
use harness_core::*;
use harness_log::ModelStop;
use harness_loop::*;
use harness_senses::SpeechRole;

fn note(hash: &str, text: &str) -> ScreenNote {
    ScreenNote {
        app: "Editor".into(),
        bundle: "org.example.editor".into(),
        window: "notes.txt".into(),
        source: "tree".into(),
        bytes: text.len() as u32,
        hash: hash.into(),
        at: 50,
        text: text.into(),
        ..ScreenNote::default()
    }
}

fn part(body: &str) -> String {
    format!("{SCREEN_HEADER}\nApp: \"Editor\". Window: \"notes.txt\".\n{body}")
}

fn send(d: &mut Driver, context: RequestContext) {
    d.send(Input::User {
        memory: None,
        content: vec![Block::text("what is this?")],
        context: Some(context),
    });
    d.reply("A list.");
    d.done(ModelStop::End);
}

fn with_screen(n: ScreenNote) -> RequestContext {
    RequestContext {
        screen: Some(Box::new(n)),
        ..ctx(None)
    }
}

fn contexts(d: &Driver) -> Vec<System> {
    let all = d.s.events().iter().filter_map(|e| match &e.event {
        Event::System(s) if s.origin == SystemOrigin::Context => Some(s.clone()),
        _ => None,
    });
    all.collect()
}

#[test]
fn the_part_follows_the_context_line_and_leaves_the_record() {
    let mut d = Driver::new(Vec::new());
    assert!(!d.s.flags().private && !d.s.flags().untrusted);
    send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    let c = contexts(&d).pop().unwrap();
    let (line, rest) = c.text.split_once('\n').unwrap();
    assert!(line.starts_with("Current date: "));
    assert_eq!(rest, part("text \"milk\""));
    let kept = c.context.unwrap().screen.unwrap();
    assert!(kept.text.is_empty());
    assert_eq!(kept.hash, "aa");
    assert!(d.s.flags().private && d.s.flags().untrusted);
    let reply = &d.requests[0].1;
    let sent = format!("{:?}", reply.messages);
    assert!(sent.contains("text \\\"milk\\\""), "{sent}");
    assert!(reply.privacy.contains(&PrivacyTag::ContainsScreen));
    d.check();
    // On load, the flags come back from the record.
    let cfg = Config::new(preset("test"), None, Vec::new());
    let (again, _) = Session::resume(cfg, d.s.id().clone(), d.s.events().to_vec(), d.now);
    assert!(again.flags().private && again.flags().untrusted);
}

#[test]
fn an_unchanged_screen_is_written_in_two_lines() {
    let mut d = Driver::new(Vec::new());
    send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    send(&mut d, with_screen(note("bb", &part("text \"eggs\""))));
    let all = contexts(&d);
    let notes: Vec<ScreenNote> = all
        .iter()
        .map(|c| *c.context.clone().unwrap().screen.unwrap())
        .collect();
    assert_eq!(
        notes.iter().map(|n| n.unchanged).collect::<Vec<_>>(),
        [false, true, false]
    );
    let two = note("aa", "").unchanged_text();
    assert!(all[1].text.ends_with(&two));
    assert_eq!(notes[1].bytes, two.len() as u32);
    assert!(all[2].text.ends_with("text \"eggs\""));
    d.check();
}

#[test]
fn the_two_lines_count_from_the_newest_full_part() {
    // T-LIV-05-4
    let mut p = preset("test");
    p.compaction.keep_turns = 2;
    let mut d = Driver::with(Config::new(p, None, Vec::new()));
    for _ in 0..6 {
        send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    }
    let unchanged: Vec<bool> = contexts(&d)
        .iter()
        .map(|c| c.context.clone().unwrap().screen.unwrap().unchanged)
        .collect();
    assert_eq!(unchanged, [false, true, true, false, true, true]);
}

#[test]
fn with_the_link_off_the_part_stands_alone() {
    let mut p = preset("test");
    p.context.link = false;
    let mut d = Driver::with(Config::new(p, None, Vec::new()));
    let failed = RequestContext {
        screen_failed: Some("senses.timeout".into()),
        screen_line: Some("The screen could not be read: timed out.".into()),
        ..ctx(None)
    };
    send(&mut d, failed);
    send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    let all = contexts(&d);
    assert_eq!(all[0].text, "The screen could not be read: timed out.");
    let kept = all[0].context.clone().unwrap();
    assert_eq!(kept.screen_failed.as_deref(), Some("senses.timeout"));
    assert_eq!(kept.screen_line, None);
    assert!(kept.date.is_empty());
    assert_eq!(all[1].text, part("text \"milk\""));
    assert!(all[1].context.clone().unwrap().date.is_empty());
}

fn watch(d: &mut Driver, max_ms: u64) -> CaptureId {
    let spec = CaptureSpec {
        kind: CaptureKind::ScreenWatch,
        sources: vec![CaptureSource::Screen],
        role: None,
        language: None,
        vocabulary: Vec::new(),
        title: None,
        dictation: None,
    };
    let by = Decider {
        scope: DeciderScope::Shell,
        app: None,
    };
    let start = CaptureInput::Start {
        spec,
        role: SpeechRole::Accurate,
        max_ms,
        by,
        opened: Opened::default(),
    };
    let outs = d.send(Input::Capture(start));
    let id = outs.iter().find_map(|o| match o {
        Output::Event(e) => match &e.event {
            Event::CaptureStart(c) => Some(c.capture.clone()),
            _ => None,
        },
        _ => None,
    });
    id.expect("a capture.start")
}

fn ends(d: &Driver) -> Vec<CaptureEnd> {
    let all = d.s.events().iter().filter_map(|e| match &e.event {
        Event::CaptureEnd(c) => Some(c.clone()),
        _ => None,
    });
    all.collect()
}

// T-LIV-15-1
#[test]
fn watch_ends_with_limit_at_twelve_hours() {
    let mut d = Driver::new(Vec::new());
    let id = watch(&mut d, 43_200_000);
    let started = d.s.captures()[0].started_at;
    let start = d.s.events().iter().find_map(|e| match &e.event {
        Event::CaptureStart(c) => Some(c.clone()),
        _ => None,
    });
    assert_eq!(start.unwrap().role, None);
    assert!(d.tick_at(started + 43_199_999).is_empty() || ends(&d).is_empty());
    let outs = d.tick_at(started + 43_200_000);
    let stop = outs.iter().any(|o| {
        matches!(o, Output::StopListening { capture, cancel: false, focus: false } if *capture == id)
    });
    assert!(stop, "the host is told to end the watch");
    let watched = CaptureInput::Watched {
        capture: id.clone(),
        reason: CaptureStop::Stopped,
        glances: 4,
        paused_ms: 0,
        error: None,
    };
    d.send(Input::Capture(watched));
    let end = ends(&d);
    assert_eq!(end.len(), 1);
    assert_eq!(end[0].reason, CaptureStop::Limit);
    assert_eq!(end[0].duration_ms, 43_200_000);
    assert_eq!((end[0].glances, end[0].paused_ms), (Some(4), Some(0)));
    assert!(d.s.captures().is_empty());
}

#[test]
fn pauses_hold_the_limit_back_and_are_summed() {
    let mut d = Driver::new(Vec::new());
    let id = watch(&mut d, 600_000);
    let t = d.s.captures()[0].started_at;
    let pause = |until| CaptureInput::Paused {
        capture: id.clone(),
        until,
    };
    d.tick_at(t + 100_000);
    d.send(Input::Capture(pause(Some(t + 400_000))));
    assert_eq!(d.s.captures()[0].paused_until, Some(t + 400_000));
    d.tick_at(t + 300_000);
    d.send(Input::Capture(pause(None)));
    assert_eq!(d.s.captures()[0].paused_until, None);
    // 200,000 ms paused (from t + 100,100 to t + 300,100): the limit
    // comes that much later.
    assert!(ends(&d).is_empty());
    let outs = d.tick_at(t + 650_000);
    assert!(!outs
        .iter()
        .any(|o| matches!(o, Output::StopListening { .. })));
    let outs = d.tick_at(t + 800_000);
    assert!(outs
        .iter()
        .any(|o| matches!(o, Output::StopListening { .. })));
    let watched = CaptureInput::Watched {
        capture: id.clone(),
        reason: CaptureStop::Stopped,
        glances: 0,
        paused_ms: 0,
        error: None,
    };
    d.send(Input::Capture(watched));
    let end = ends(&d).pop().unwrap();
    assert_eq!(end.paused_ms, Some(200_000));
    let only: Vec<&str> = d.s.events().iter().map(|e| e.event.type_name()).collect();
    assert!(!only.contains(&"transcript"));
}

// T-LIV-11-3
#[test]
fn unfinished_watch_is_sealed_on_load() {
    let mut d = Driver::new(Vec::new());
    let id = watch(&mut d, 43_200_000);
    let cfg = Config::new(preset("test"), None, Vec::new());
    let (again, _) = Session::resume(cfg, d.s.id().clone(), d.s.events().to_vec(), d.now + 5);
    let end = again.events().iter().rev().find_map(|e| match &e.event {
        Event::CaptureEnd(c) => Some(c.clone()),
        _ => None,
    });
    let end = end.expect("a capture.end");
    assert_eq!(end.capture, id);
    assert_eq!(end.reason, CaptureStop::Failed);
    assert_eq!(end.error.unwrap().code, "capture.interrupted");
}

#[test]
fn flags_after_reload_match_live_flags() {
    // T-LIV-04-3
    let events = harness_testkit::fixtures::senses_glance().events;
    let first = events
        .iter()
        .position(|e| matches!(e.event, Event::TurnStart(_)));
    let load = |events: &[SessionEvent]| {
        let cfg = Config::new(preset("test"), None, Vec::new());
        let id = events[0].session.clone();
        let (s, _) = Session::resume(cfg, id, events.to_vec(), 1_000_000);
        s.flags()
    };
    let before = load(&events[..first.unwrap()]);
    assert!(!before.private && !before.untrusted);
    let after = load(&events);
    assert!(after.private && after.untrusted);
    // As a live session that ran one screen turn has them.
    let mut d = Driver::new(Vec::new());
    send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    assert_eq!(
        (d.s.flags().private, d.s.flags().untrusted),
        (after.private, after.untrusted)
    );
}

#[test]
fn a_summary_of_the_full_parts_turn_makes_the_next_part_full() {
    // The window forced a summary of a kept turn after the two lines were
    // written: the newest part after a compaction is the next full one.
    let mut d = Driver::new(Vec::new());
    send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    let mut events = d.s.events().to_vec();
    let last = events.last().unwrap().clone();
    let turn = events.iter().find_map(|e| e.turn.clone()).unwrap();
    let summary = Summary {
        text: "They asked what this was.".into(),
        turns: vec![turn],
        carry: Vec::new(),
    };
    events.push(SessionEvent {
        seq: last.seq + 1,
        turn: None,
        step: None,
        event: Event::Compacted(Compacted {
            through_seq: last.seq,
            trimmed: Vec::new(),
            summary: Some(summary),
            tokens_before: 100,
            tokens_after: 10,
        }),
        ..last
    });
    let cfg = Config::new(preset("test"), None, Vec::new());
    d.s = Session::resume(cfg, d.s.id().clone(), events, d.now).0;
    send(&mut d, with_screen(note("aa", &part("text \"milk\""))));
    let unchanged: Vec<bool> = contexts(&d)
        .iter()
        .map(|c| c.context.clone().unwrap().screen.unwrap().unchanged)
        .collect();
    assert_eq!(unchanged, [false, true, false]);
}
