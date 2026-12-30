// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The quick ask's prepared glance, the person's list of windows never
//! read, the screen switch, and what a purge and the audit keep.

mod computer_bench;
mod screen_bench;

use computer_bench::*;
use harness_core::capture::CaptureStop;
use harness_core::*;
use harness_host::*;
use screen_bench::*;

fn prepare(b: &Bench, c: &Caller, s: &SessionId) -> Result<GlancePreview, HostError> {
    b.m.block_on(b.m.host.prepare_glance(c, s))
}

/// The bench with `Report A` in front.
fn report() -> (Bench, SessionId) {
    let b = screen_bench();
    let s = b.create("on_ask");
    b.desk
        .show(app(NOTES, "Notes"), "Report A", &["text \"one\""]);
    (b, s)
}

#[test]
fn prepared_glance_is_used_by_the_next_flagged_input() {
    // T-LIV-09-1
    let (b, s) = report();
    let seen = prepare(&b, &b.a, &s).unwrap();
    assert!(seen.included);
    assert_eq!(seen.window, "Report A");
    b.desk
        .show(app(NOTES, "Notes"), "Report B", &["text \"two\""]);
    b.m.advance(30_000);
    let before = b.desk.glances();
    send(&b, &s, true);
    assert_eq!(notes(&b, &s)[0].window, "Report A");
    assert_eq!(b.desk.glances(), before, "no new glance");
    send(&b, &s, true);
    assert_eq!(notes(&b, &s)[1].window, "Report B", "nothing was held");
}

#[test]
fn prepared_glance_expires_after_120_s() {
    // T-LIV-09-2
    let (b, s) = report();
    prepare(&b, &b.a, &s).unwrap();
    b.desk
        .show(app(NOTES, "Notes"), "Report B", &["text \"two\""]);
    b.m.advance(120_001);
    send(&b, &s, true);
    assert_eq!(notes(&b, &s)[0].window, "Report B");
    assert_eq!(b.desk.glances(), 2);
}

#[test]
fn prepare_glance_is_refused_for_a_view() {
    // T-LIV-09-3
    let (b, s) = report();
    let v = view(&b);
    assert_eq!(prepare(&b, &v, &s).unwrap_err(), HostError::Unauthorized);
    assert_eq!(b.desk.glances(), 0);
}

#[test]
fn exclusion_list_is_capped_at_100() {
    // T-LIV-06-3
    let b = screen_bench();
    let add = |e: &str| b.m.block_on(b.m.host.exclude_screen(&b.a, e.into()));
    let have =
        b.m.block_on(b.m.host.screen_exclusions(&b.a))
            .unwrap()
            .len();
    for i in have..100 {
        add(&format!("org.example.app{i}")).unwrap();
    }
    let full = add("org.example.more").unwrap_err();
    assert!(
        format!("{full:?}").contains("computer.exclusions_full"),
        "{full:?}"
    );
    assert!(add("title:ab").is_err());
    let list = b.m.block_on(b.m.host.screen_exclusions(&b.a)).unwrap();
    assert_eq!(list.len(), 100);
}

#[test]
fn excluding_an_app_drops_its_buffered_glances() {
    // T-LIV-06-4
    let b = screen_bench();
    let s = b.create("on_ask");
    watch(&b, &s).unwrap();
    let editor = app("org.example.editor", "Editor");
    for i in 0..7 {
        match i < 5 {
            true => b
                .desk
                .show(app(MAIL, "Mail"), &format!("Mail {i}"), &["row \"a\""]),
            false => b
                .desk
                .show(editor.clone(), &format!("Ed {i}"), &["text \"b\""]),
        }
        b.desk.advance(1_000);
    }
    assert_eq!(b.desk.ring_len(&s), 7);
    b.m.block_on(b.m.host.exclude_screen(&b.a, MAIL.into()))
        .unwrap();
    assert_eq!(b.desk.ring_len(&s), 2);
}

#[test]
fn screen_switch_off_offers_no_screen_tool() {
    // T-LIV-16-3
    let b = screen_bench();
    b.switch(Switch::Screen, false);
    let s = b.create("on_ask");
    send(&b, &s, true);
    let offered = b.offered(&s);
    assert!(!offered
        .iter()
        .any(|t| t == "screen_read" || t == "screen_point"));
    assert_eq!(b.desk.glances(), 0);
    let skipped = last_context(&b, &s).screen_skipped;
    assert_eq!(skipped.as_deref(), Some("grant"));
}

#[test]
fn purge_ends_the_watch_then_forgets() {
    // T-LIV-31-1
    let b = screen_bench();
    let s = b.create("on_ask");
    watch(&b, &s).unwrap();
    for i in 0..3 {
        b.desk
            .show(app(NOTES, "Notes"), &format!("Page {i}"), &["text \"p\""]);
        b.desk.advance(1_000);
    }
    assert_eq!(b.desk.ring_len(&s), 3);
    let from = b.m.log(&s).last().map_or(0, |e| e.seq);
    let mut sub = b.m.block_on(b.m.host.subscribe(&b.a, &s, from)).unwrap();
    b.m.block_on(b.m.host.purge(&b.shell, &AppId::from("chat")))
        .unwrap();
    b.m.run();
    let order = b.desk.order();
    let unwatch = order
        .iter()
        .rposition(|m| *m == "unwatch")
        .expect("unwatch");
    let forget = order.iter().rposition(|m| *m == "forget").expect("forget");
    assert!(unwatch < forget, "{order:?}");
    assert_eq!(b.desk.ring_len(&s), 0);
    let mut end = None;
    while let Some(e) = b.m.block_on(sub.next()) {
        if let Event::CaptureEnd(c) = e.event {
            end = Some(c.reason);
        }
    }
    assert_eq!(end, Some(CaptureStop::Cancelled), "written before removal");
    assert!(b.m.log(&s).is_empty());
}

#[test]
fn audit_never_holds_screen_text() {
    // T-LIV-31-2
    let lines = ["text \"zebra-7731\""];
    let b = with_desk(scene());
    b.desk.show(app(NOTES, "Notes"), "zebra-title", &lines);
    let s = b.create("on_ask");
    send(&b, &s, true);
    let id = watch(&b, &s).unwrap();
    b.desk.advance(1_000);
    stop(&b, &s, &id);
    let audit = audit_text(&b);
    assert_eq!(audit.matches("zebra").count(), 0, "{audit}");
    let screen = audit.lines().filter(|l| l.starts_with("screen.context"));
    let screen: Vec<&str> = screen.collect();
    assert_eq!(screen.len(), 1, "{audit}");
    assert!(screen[0].ends_with(" bytes"), "{audit}");
}
