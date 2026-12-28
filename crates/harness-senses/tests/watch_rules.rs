// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules of the watch: the windows never read, when a watch glance is
//! due, the ring and reading from it, and the back-off of a slow window.

mod support;

use harness_core::kits::computer_errors::{BAD_INPUT, EXCLUDED_APP, NO_GLANCE, NO_WATCH};
use harness_core::{CaptureId, SessionId};
use harness_senses::screen::contract::wait;
use harness_senses::screen::fake::{ScriptedDesktop, Win};
use harness_senses::screen::Desktop;
use harness_senses::watch::pacer::*;
use harness_senses::watch::recall::*;
use harness_senses::watch::*;
use std::sync::Arc;
use support::*;

struct Quiet;
impl WatchSink for Quiet {
    fn ended(&self, _: &SessionId, _: &str, _: &str, _: WatchEnd) {}
}

fn watch(b: &Bed) {
    let cap = CaptureId::new("cap_0001");
    wait(b.desk.watch(&b.session, &cap, Arc::new(Quiet))).unwrap();
}

fn kept(app: &str, at: u64, bytes: usize) -> Glance {
    Glance {
        app: app.into(),
        bundle: format!("org.example.{}", app.to_lowercase()),
        window: "w".into(),
        text: "x".repeat(bytes),
        at,
        ..Glance::default()
    }
}

// T-LIV-06-1
#[test]
fn is_excluded_matches_defaults_and_person_entries() {
    let person = vec![
        parse_exclusion("com.example.mail").unwrap(),
        parse_exclusion("title:bank").unwrap(),
    ];
    assert!(is_excluded("COM.EXAMPLE.MAIL", "Inbox", false, &person));
    assert!(is_excluded(
        "com.example.browser",
        "My Bank - Accounts",
        false,
        &person
    ));
    assert!(!is_excluded("com.example.browser", "News", false, &person));
    assert!(is_excluded("com.example.browser", "News", true, &person));
    let default = harness_senses::screen::lists::EXCLUDED_BY_DEFAULT[0].trim_end_matches('*');
    assert!(is_excluded(default, "x", false, &[]));
    assert_eq!(parse_exclusion("title:ab").unwrap_err().code, BAD_INPUT);
    assert_eq!(parse_exclusion("a b").unwrap_err().code, BAD_INPUT);
}

// T-LIV-06-2
#[test]
fn excluded_app_is_never_read() {
    let vault = Win::new(
        app("org.example.vault", "Vault"),
        "Secrets",
        &["text \"hunter2\""],
    );
    let b = bed(scene()
        .window(vault)
        .front("org.example.vault")
        .excluded("org.example.vault"));
    let ask = GlanceAsk {
        cap: 8_192,
        reuse_ms: 0,
        flash: false,
    };
    let (g, _) = prepare(wait(b.desk.glance(&b.session, ask)).unwrap());
    let part = screen_part(&g, 1_200);
    assert_eq!(
        part.text.lines().nth(1),
        Some("App: \"Vault\" (excluded; not read)")
    );
    assert!(!part.text.contains("hunter2"));
    for name in ["vault", "VAULT"] {
        let done = b.run("screen_read", input(&[("app", s(name))]));
        assert_eq!(done.error.as_ref().unwrap().code, EXCLUDED_APP);
        assert!(!text(&done).contains("hunter2"));
    }
    watch(&b);
    b.desk.show(
        app("org.example.vault", "Vault"),
        "Secrets",
        &["text \"hunter2\""],
    );
    b.desk.advance(120_000);
    let recalled = wait(b.desk.recall(&b.session, 2, None));
    assert!(recalled.is_err() || !recalled.unwrap().text.contains("hunter2"));
    assert_eq!(b.desk.ring_len(&b.session), 0);
}

fn focus(window: &str, at: u64) -> WatchEvent {
    WatchEvent::Focus {
        window: window.into(),
        at,
    }
}

fn typed(window: &str, at: u64) -> WatchEvent {
    WatchEvent::Text {
        window: window.into(),
        at,
    }
}

// T-LIV-12-1
#[test]
fn focus_change_glances_after_300_ms() {
    let mut p = Pacer::new();
    p.event(&focus("w1", 1_000));
    assert_eq!(p.due_at(), Some(1_300));
    assert_eq!(p.take(1_299), None);
    p.event(&focus("w2", 1_100));
    assert_eq!(p.take(1_399), None);
    assert_eq!(p.take(1_400), Some("w2".into()));
    assert_eq!(p.due_at(), None);
}

// T-LIV-12-2
#[test]
fn text_changes_wait_for_quiet_and_ten_seconds() {
    let mut p = Pacer::new();
    assert!(p.took("w", 0, 10, "h1"));
    p.event(&typed("w", 2_000));
    assert_eq!(p.due_at(), Some(10_000));
    p.event(&typed("w", 9_500));
    assert_eq!(p.due_at(), Some(10_500));
    assert_eq!(p.take(10_499), None);
    assert_eq!(p.take(10_500), Some("w".into()));
    // An unchanged glance is dropped.
    assert!(!p.took("w", 10_500, 10, "h1"));
}

// T-LIV-12-3
#[test]
fn glances_are_never_closer_than_one_second() {
    let mut p = Pacer::new();
    p.took("w1", 5_000, 10, "a");
    p.event(&focus("w2", 5_100));
    assert_eq!(p.due_at(), Some(6_000));
    assert_eq!(p.take(5_999), None);
    assert_eq!(p.take(6_000), Some("w2".into()));
}

// T-LIV-12-4
#[test]
fn no_events_no_glances() {
    let p = Pacer::new();
    assert_eq!(p.due_at(), None);
    let b = bed(scene());
    watch(&b);
    b.desk.advance(3_600_000);
    assert_eq!(b.desk.glances(), 0);
}

// T-LIV-13-1
#[test]
fn recall_ring_keeps_20_glances_10_minutes_256_kib() {
    let mut r = Recall::new();
    for i in 0..25 {
        r.push(kept("Mail", i * 1_000, 10), i * 1_000);
    }
    assert_eq!(r.len(), RECALL_GLANCES);
    r.push(kept("Mail", 700_000, 10), 700_000);
    assert_eq!(r.len(), 1, "older than ten minutes are dropped");
    for i in 0..5 {
        r.push(kept("Mail", 700_000 + i, 60_000), 700_000 + i);
    }
    assert!(r.bytes() <= RECALL_BYTES, "{}", r.bytes());
    assert_eq!(r.len(), 4);
}

// T-LIV-13-2
#[test]
fn recall_returns_the_nearest_glance() {
    let mut r = Recall::new();
    let now = 600_000;
    for at in [0, 300_000, 420_000, 480_000] {
        r.push(kept("Mail", at, 4), now);
    }
    r.push(kept("Editor", 470_000, 4), now);
    assert_eq!(r.nearest(now, 2, None).unwrap().at, 480_000);
    assert_eq!(r.nearest(now, 2, Some("mail")).unwrap().at, 480_000);
    assert_eq!(
        r.nearest(now, 2, Some("org.example.editor")).unwrap().app,
        "Editor"
    );
    assert_eq!(r.nearest(now, 5, None).unwrap().at, 300_000);
    assert_eq!(r.nearest(now, 10, None).unwrap().at, 0);
    assert_eq!(r.nearest(now, 11, None).unwrap_err().code, BAD_INPUT);
    let mut empty = Recall::new();
    let e = empty.nearest(now, 3, None).unwrap_err();
    assert_eq!(
        (e.code, e.message.as_str()),
        (NO_GLANCE, "Nothing was kept from about 3 minutes ago.")
    );
    assert_eq!(
        ago_suffix(now, 480_000),
        "(as it was 2 minutes ago; refs cannot be used)"
    );
    assert_eq!(
        ago_suffix(now, now),
        "(as it was 1 minutes ago; refs cannot be used)"
    );
}

// T-LIV-13-3
#[test]
fn screen_read_ago_marks_the_past_and_drops_refs() {
    let b = bed(scene());
    watch(&b);
    let lines = [
        "list \"Messages\"",
        "  row \"Invoice 4411 from Acme\" = \"unread\"",
        "  row \"Lunch on Friday\"",
    ];
    b.desk.show(app(MAIL, "Mail"), "Inbox", &lines);
    b.desk.advance(300);
    b.desk.advance(120_000);
    let done = b.run(
        "screen_read",
        input(&[("ago", harness_core::Value::from(2u64))]),
    );
    assert!(done.error.is_none(), "{:?}", done.error);
    let text = text(&done);
    assert!(
        text.starts_with(&format!(
            "{FIRST}\nMail: \"Inbox\" (as it was 2 minutes ago; refs cannot be used)"
        )),
        "{text}"
    );
    assert!(text.contains("row \"Invoice 4411 from Acme\""));
    assert!(!text.contains("[ref="));
    let bad = b.run(
        "screen_read",
        input(&[("ago", harness_core::Value::from(11u64))]),
    );
    assert_eq!(
        bad.error.unwrap().message,
        "ago must be from 1 to 10 (minutes)."
    );
}

// T-LIV-13-4
#[test]
fn ago_without_a_watch_is_no_watch() {
    let b = bed(scene());
    let done = b.run(
        "screen_read",
        input(&[("ago", harness_core::Value::from(3u64))]),
    );
    let e = done.error.unwrap();
    assert_eq!(e.code, NO_WATCH);
    assert_eq!(
        e.message,
        "No screen watch is running, so the past screen is not known."
    );
}

// T-LIV-30-1
#[test]
fn slow_window_backs_off_to_thirty_seconds() {
    let mut p = Pacer::new();
    for (i, h) in ["a", "b", "c"].iter().enumerate() {
        assert_eq!(p.interval_ms("w"), SAME_WINDOW_MS);
        p.took("w", i as u64 * 40_000, 200, h);
    }
    assert_eq!(p.interval_ms("w"), SLOW_WINDOW_MS);
    p.event(&typed("w", 80_500));
    assert_eq!(p.due_at(), Some(110_000));
    p.took("w", 110_000, 100, "d");
    assert_eq!(p.interval_ms("w"), SAME_WINDOW_MS);
    let _ = ScriptedDesktop::new();
}
