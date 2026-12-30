// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A screen watch through the host: what the log keeps of it, one per
//! session, watch mode's screen in every turn, and its pause.

mod computer_bench;
mod screen_bench;

use computer_bench::*;
use harness_core::capture::CaptureStop;
use harness_core::*;
use harness_host::*;
use harness_senses::screen::Desktop;
use harness_senses::watch::{WatchEnd, WatchSink, WatchState};
use screen_bench::*;
use std::sync::Arc;

/// The code of a capture error.
fn code(e: HostError) -> String {
    match e {
        HostError::Capture { code, .. } => code,
        other => format!("{other:?}"),
    }
}

#[test]
fn watch_logs_only_start_and_end() {
    // T-LIV-11-2
    let b = with_desk(scene().plant(NOTES, "zebra plan"));
    let s = b.create("on_ask");
    let id = watch(&b, &s).unwrap();
    for i in 0..5 {
        let (app_id, name) = [(NOTES, "Notes"), (MAIL, "Mail")][i % 2];
        b.desk.show(
            app(app_id, name),
            &format!("Window {i}"),
            &["text \"zebra plan\""],
        );
        b.desk.advance(1_000);
    }
    stop(&b, &s, &id);
    let log = b.m.log(&s);
    let starts = log
        .iter()
        .filter(|e| matches!(e.event, Event::CaptureStart(_)));
    assert_eq!(starts.count(), 1);
    let ends = ends(&b, &s);
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0].glances, Some(5));
    assert_eq!(ends[0].reason, CaptureStop::Stopped);
    let text = serde_json::to_string(&log).unwrap();
    assert_eq!(text.matches("zebra").count(), 0, "{text}");
}

#[test]
fn second_watch_in_a_session_is_busy() {
    // T-LIV-11-4
    let b = screen_bench();
    let s = b.create("on_ask");
    watch(&b, &s).unwrap();
    let again = watch(&b, &s).unwrap_err();
    assert_eq!(code(again), "capture.busy");
    assert_eq!(b.m.host.list_captures(&b.a).len(), 1);
}

#[test]
fn watch_mode_adds_the_screen_to_every_turn() {
    // T-LIV-14-1
    let b = screen_bench();
    let s = b.create("watch");
    b.desk
        .show(app(NOTES, "Notes"), "notes.txt", &["text \"plan\""]);
    watch(&b, &s).unwrap();
    for _ in 0..3 {
        send(&b, &s, false);
    }
    let unchanged: Vec<bool> = notes(&b, &s).iter().map(|n| n.unchanged).collect();
    assert_eq!(unchanged, vec![false, true, true]);
}

#[test]
fn watch_mode_falls_back_to_on_ask_when_the_watch_ends() {
    // T-LIV-14-2
    let b = screen_bench();
    let s = b.create("watch");
    let id = watch(&b, &s).unwrap();
    stop(&b, &s, &id);
    send(&b, &s, false);
    assert!(last_context(&b, &s).screen.is_none());
    send(&b, &s, true);
    assert!(last_context(&b, &s).screen.is_some());
}

#[test]
fn buffered_glance_is_reused_only_when_fresh() {
    // T-LIV-14-3
    let b = screen_bench();
    let s = b.create("watch");
    let id = watch(&b, &s).unwrap();
    b.desk
        .show(app(NOTES, "Notes"), "notes.txt", &["text \"plan\""]);
    b.desk.advance(1_500);
    let before = b.desk.walks();
    send(&b, &s, false);
    assert_eq!(b.desk.walks(), before, "a glance 1,500 ms old is used");
    b.desk.advance(5_000);
    send(&b, &s, false);
    assert_eq!(b.desk.walks(), before + 1, "one 5,000 ms old is not");
    stop(&b, &s, &id);
}

#[test]
fn resume_is_refused_for_a_view() {
    // T-LIV-15-3
    let b = screen_bench();
    let s = b.create("on_ask");
    let id = watch(&b, &s).unwrap();
    let paused = b.m.host.pause_capture(&b.a, &s, &id, Some(10));
    b.m.block_on(paused).unwrap();
    let v = view(&b);
    let refused = b.m.block_on(b.m.host.resume_capture(&v, &s, &id, None));
    assert_eq!(code(refused.unwrap_err()), "capture.caller");
    let info = b.m.host.list_captures(&b.a);
    assert!(info[0].paused_until.is_some(), "still paused");
}

#[test]
fn pause_range_is_one_to_sixty_minutes() {
    // T-LIV-15-4
    let b = screen_bench();
    let s = b.create("on_ask");
    let id = watch(&b, &s).unwrap();
    for bad in [0, 61] {
        let paused = b.m.host.pause_capture(&b.a, &s, &id, Some(bad));
        match b.m.block_on(paused) {
            Err(HostError::InvalidInput(why)) => assert!(why.contains("1 to 60"), "{why}"),
            other => panic!("{bad} minutes: {other:?}"),
        }
    }
    let paused = b.m.host.pause_capture(&b.a, &s, &id, Some(60));
    let until = b.m.block_on(paused).unwrap();
    assert_eq!(until, b.m.clock.now_ms() + 3_600_000);
}

/// Whether the desktop runs a watch of `s`.
fn desk_state(b: &Bench, s: &SessionId) -> WatchState {
    b.m.block_on(b.desk.watch_state(s))
}

/// Hears nothing.
struct Deaf;

impl WatchSink for Deaf {
    fn ended(&self, _: &SessionId, _: &str, _: &str, _: WatchEnd) {}
}

#[test]
fn a_restart_ends_the_watch_at_the_desktop() {
    // T-LIV-11-5
    let b = screen_bench();
    let s = b.create("watch");
    watch(&b, &s).unwrap();
    let r = b.restarted();
    assert_eq!(ends(&r, &s)[0].reason, CaptureStop::Failed);
    assert_eq!(desk_state(&r, &s), WatchState::Off);
    r.desk
        .show(app(NOTES, "Notes"), "notes.txt", &["text \"plan\""]);
    r.desk.advance(1_000);
    assert_eq!(r.desk.ring_len(&s), 0);
    send(&r, &s, false);
    assert!(last_context(&r, &s).screen.is_none());
}

#[test]
fn watch_mode_uses_only_the_hosts_own_watch() {
    // T-LIV-14-4
    let b = screen_bench();
    let s = b.create("watch");
    let other = CaptureId::new("cap_0009");
    let started = b.desk.watch(&s, &other, Arc::new(Deaf));
    b.m.block_on(started).unwrap();
    send(&b, &s, false);
    assert!(last_context(&b, &s).screen.is_none());
}

#[test]
fn switch_off_ends_the_watch_as_revoked_at_the_next_turn() {
    // T-LIV-15-5
    let b = screen_bench();
    let s = b.create("watch");
    watch(&b, &s).unwrap();
    b.desk
        .show(app(NOTES, "Notes"), "notes.txt", &["text \"plan\""]);
    b.desk.advance(1_000);
    assert_eq!(b.desk.ring_len(&s), 1);
    b.switch(Switch::Screen, false);
    send(&b, &s, false);
    assert_eq!(ends(&b, &s)[0].reason, CaptureStop::Revoked);
    assert_eq!(desk_state(&b, &s), WatchState::Off);
    assert_eq!(b.desk.ring_len(&s), 0);
    assert!(last_context(&b, &s).screen.is_none());
}

#[test]
fn switch_off_ends_the_watch_as_revoked_at_the_next_tick() {
    // T-LIV-15-6
    let b = screen_bench();
    let s = b.create("on_ask");
    watch(&b, &s).unwrap();
    b.switch(Switch::Screen, false);
    b.m.advance(1_000);
    assert_eq!(ends(&b, &s)[0].reason, CaptureStop::Revoked);
    assert_eq!(desk_state(&b, &s), WatchState::Off);
}

/// The desktop runs a watch of `s` that the host never started, over a
/// window showing `secret`.
fn orphan(b: &Bench, s: &SessionId, secret: &str) {
    let other = CaptureId::new("cap_0009");
    let started = b.desk.watch(s, &other, Arc::new(Deaf));
    b.m.block_on(started).unwrap();
    let line = format!("text \"{secret}\"");
    b.desk
        .show(app(NOTES, "Notes"), "notes.txt", &[line.as_str()]);
    b.desk.advance(1_000);
    assert_eq!(b.desk.ring_len(s), 1, "the desktop kept it");
}

#[test]
fn screen_read_ago_uses_only_the_hosts_own_watch() {
    // T-LIV-14-4, with `screen_read {ago}`
    let b = screen_bench();
    let s = b.create("on_ask");
    orphan(&b, &s, "orphan-secret");
    b.call(&s, "screen_read", r#"{"ago":1}"#);
    assert_eq!(b.last_code(&s).as_deref(), Some("computer.no_watch"));
    assert!(!b.log_text(&s).contains("orphan-secret"));
}

#[test]
fn screen_read_ago_reads_the_hosts_own_watch() {
    let b = screen_bench();
    let s = b.create("on_ask");
    watch(&b, &s).unwrap();
    b.desk
        .show(app(NOTES, "Notes"), "notes.txt", &["text \"kept-plan\""]);
    b.desk.advance(1_000);
    b.call(&s, "screen_read", r#"{"ago":1}"#);
    assert!(b.last(&s).contains("kept-plan"), "{}", b.last(&s));
}

#[test]
fn a_load_stops_a_watch_the_host_does_not_hold() {
    // A crash between the desktop's watch and its `capture.start`.
    let b = screen_bench();
    let s = b.create("on_ask");
    orphan(&b, &s, "orphan-secret");
    let r = b.restarted();
    assert_eq!(desk_state(&r, &s), WatchState::Off);
    assert_eq!(r.desk.ring_len(&s), 0);
    assert!(ends(&r, &s).is_empty(), "the log never had it");
}

#[test]
fn a_watch_the_desktop_would_not_stop_is_stopped_at_a_later_tick() {
    let b = screen_bench();
    let s = b.create("on_ask");
    orphan(&b, &s, "orphan-secret");
    b.desk.fail_unwatch(1);
    let r = b.restarted();
    assert_eq!(desk_state(&r, &s), WatchState::Running);
    r.m.advance(1_000);
    assert_eq!(desk_state(&r, &s), WatchState::Off);
}

#[test]
fn switch_off_then_on_between_checks_ends_the_watch_as_revoked() {
    // T-LIV-15-5, with the switch back on before the next use
    let b = screen_bench();
    let s = b.create("watch");
    watch(&b, &s).unwrap();
    b.switch(Switch::Screen, false);
    b.desk
        .show(app(NOTES, "Notes"), "notes.txt", &["text \"while-off\""]);
    b.desk.advance(1_000);
    b.switch(Switch::Screen, true);
    b.switch(Switch::Control, true);
    send(&b, &s, false);
    assert!(last_context(&b, &s).screen.is_none());
    assert_eq!(ends(&b, &s)[0].reason, CaptureStop::Revoked);
    assert_eq!(desk_state(&b, &s), WatchState::Off);
    b.call(&s, "screen_read", r#"{"ago":1}"#);
    assert_eq!(b.last_code(&s).as_deref(), Some("computer.no_watch"));
    assert!(!b.log_text(&s).contains("while-off"));
}

#[test]
fn switch_off_then_on_ends_the_watch_at_the_next_tick_or_recall() {
    for by_tick in [true, false] {
        let b = screen_bench();
        let s = b.create("on_ask");
        watch(&b, &s).unwrap();
        b.switch(Switch::Screen, false);
        b.desk
            .show(app(NOTES, "Notes"), "notes.txt", &["text \"while-off\""]);
        b.desk.advance(1_000);
        b.switch(Switch::Screen, true);
        if by_tick {
            b.m.advance(1_000);
        } else {
            b.call(&s, "screen_read", r#"{"ago":1}"#);
            assert_eq!(b.last_code(&s).as_deref(), Some("computer.no_watch"));
        }
        assert_eq!(ends(&b, &s)[0].reason, CaptureStop::Revoked, "{by_tick}");
        assert_eq!(desk_state(&b, &s), WatchState::Off);
        assert!(!b.log_text(&s).contains("while-off"));
    }
}
