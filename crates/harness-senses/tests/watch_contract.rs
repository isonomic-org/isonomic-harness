// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The watch suite over the scripted desktop, its canaries, and the
//! indicators, sharing and pointing rules it rests on.

mod support;

use harness_core::kits::computer_errors::{NO_WATCH, STALE_REF, TOO_LONG};
use harness_core::senses::errors::SENSES_UNAVAILABLE;
use harness_core::{CaptureId, SessionId, Value};
use harness_senses::screen::contract::{wait, Bench};
use harness_senses::screen::fake::{Fault, ScriptedDesktop, Win};
use harness_senses::screen::{Desktop, Recognised};
use harness_senses::watch::contract::{complete, run, CASES};
use harness_senses::watch::*;
use std::sync::Arc;
use support::*;

struct Quiet;

impl WatchSink for Quiet {
    fn ended(&self, _: &SessionId, _: &str, _: &str, _: WatchEnd) {}
}

fn start(desk: &ScriptedDesktop, s: &SessionId) -> Result<(), harness_senses::SenseError> {
    wait(desk.watch(s, &CaptureId::new("cap_1"), Arc::new(Quiet)))
}

fn sid() -> SessionId {
    SessionId::new("ses_1")
}

#[test]
fn scripted_desktop_passes_watch_contract() {
    let desk = ScriptedDesktop::new();
    let report = wait(run(&desk));
    assert_eq!(report.backend, "host");
    assert_eq!(report.checks.len(), CASES.len());
    assert_eq!(report.passed(), 15, "{:?}", report.checks);
    assert!(complete(&report));
    assert_eq!(desk.overlaps(), 0);
}

#[test]
fn each_watch_canary_fails_its_case() {
    for (fault, case) in [
        (Fault::GlanceKeepsRefs, 1),
        (Fault::GlancesWithoutEvents, 4),
        (Fault::PauseKeepsRing, 8),
        (Fault::WatchWithoutMark, 6),
    ] {
        let report = wait(run(&ScriptedDesktop::new().fault(fault)));
        let failed = report.failed();
        assert_eq!(failed, vec![case], "{fault:?}: {:?}", report.checks);
        assert!(!complete(&report));
    }
}

// T-LIV-15-2
#[test]
fn pause_drops_the_buffer_and_stops_glances() {
    let desk = scene();
    let s = sid();
    start(&desk, &s).unwrap();
    for i in 0..4 {
        desk.show(
            app(NOTES, "Notes"),
            &format!("Page {i}"),
            &[&format!("text \"p{i}\"")],
        );
        desk.advance(1_000);
    }
    assert_eq!(desk.ring_len(&s), 4);
    let taken = desk.glances();
    wait(desk.pause_watch(&s, desk.now_ms() + 3_600_000)).unwrap();
    for i in 0..3 {
        desk.show(app(MAIL, "Mail"), &format!("Mail {i}"), &["text \"m\""]);
        desk.advance(1_000);
    }
    assert_eq!(desk.ring_len(&s), 0);
    assert_eq!(desk.glances(), taken);
    assert_eq!(wait(desk.recall(&s, 1, None)).unwrap_err().code, NO_WATCH);
}

// T-LIV-16-1
#[test]
fn watch_requires_a_visible_indicator() {
    let desk = scene().no_indicator();
    let s = sid();
    assert_eq!(start(&desk, &s).unwrap_err().code, SENSES_UNAVAILABLE);
    assert_eq!(wait(desk.indicators()).unwrap().eye, EyeMark::None);
}

// T-LIV-16-2
#[test]
fn eye_mark_follows_the_watch() {
    let desk = scene();
    let s = sid();
    let eye = || wait(desk.indicators()).unwrap().eye;
    start(&desk, &s).unwrap();
    assert_eq!(eye(), EyeMark::Watching);
    wait(desk.pause_watch(&s, 60_000)).unwrap();
    assert_eq!(eye(), EyeMark::Paused);
    wait(desk.resume_watch(&s)).unwrap();
    assert_eq!(eye(), EyeMark::Watching);
    wait(desk.unwatch(&s)).unwrap();
    assert_eq!(eye(), EyeMark::None);
}

// T-LIV-17-1
#[test]
fn overlays_are_hidden_from_sharing_by_default() {
    let desk = scene();
    let s = sid();
    start(&desk, &s).unwrap();
    let before = wait(desk.indicators()).unwrap();
    assert_eq!(before.share, ShareState::Hidden);
    assert_eq!(
        wait(desk.set_share_visible(true)).unwrap(),
        ShareState::Visible
    );
    let after = wait(desk.indicators()).unwrap();
    assert_eq!(after.share, ShareState::Visible);
    assert_eq!(after.eye, before.eye);
    let unknown = scene().share_unknown();
    assert_eq!(
        wait(unknown.indicators()).unwrap().share,
        ShareState::Unknown
    );
}

// T-LIV-17-2
#[test]
fn share_state_text_never_claims_invisibility_when_unknown() {
    assert_eq!(share_text(ShareState::Hidden), "Hidden from sharing");
    assert_eq!(share_text(ShareState::Visible), "Visible when sharing");
    assert_eq!(
        share_text(ShareState::Unknown),
        "May be visible to others on this system"
    );
}

// T-LIV-17-3
#[test]
fn own_overlay_is_left_out_of_a_recognised_read() {
    let mut win = Win::new(app("org.example.game", "Game"), "Level 2", &[]);
    win.no_tree = Some(vec![Recognised {
        text: "Start".into(),
        x: 40,
        y: 20,
    }]);
    let desk = scene().window(win).front("org.example.game");
    desk.mark("zebra");
    let b = bed(desk);
    let done = b.run("screen_read", input(&[]));
    assert_eq!(meta(&done, "overlay"), Some(&Value::from("excluded")));
    assert!(!text(&done).contains("zebra"));
    assert!(text(&done).contains("Start"));
}

fn plans() -> ScriptedDesktop {
    let mut lines: Vec<String> = (1..7).map(|i| format!("button \"B{i}\"")).collect();
    lines.push("button \"Buy\"".into());
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    ScriptedDesktop::new().window(Win::new(app(NOTES, "Notes"), "Plans", &lines))
}

// T-LIV-19-1
#[test]
fn point_changes_no_view() {
    let desk = plans();
    let s = sid();
    let mut view = wait(desk.read(&s, Some(NOTES))).unwrap();
    for _ in 1..7 {
        view = wait(desk.read(&s, Some(NOTES))).unwrap();
    }
    assert_eq!(view.state, 7);
    assert!(view.text.contains("button \"Buy\" [ref=e7]"));
    let p = wait(desk.point(&s, 7, "e7", "Click here")).unwrap();
    assert_eq!(p.label, "button \"Buy\"");
    assert!(p.shown);
    let again = wait(desk.read(&s, Some(NOTES))).unwrap();
    assert_eq!(again.text, view.text);
    assert!(Bench::sent(&desk) == 0);
}

// T-LIV-19-2
#[test]
fn point_refuses_a_stale_ref() {
    let desk = plans();
    let s = sid();
    for _ in 0..7 {
        wait(desk.read(&s, Some(NOTES))).unwrap();
    }
    desk.change(NOTES, vec!["button \"Sold\"".into()]);
    assert_eq!(wait(desk.read(&s, Some(NOTES))).unwrap().state, 8);
    let e = wait(desk.point(&s, 7, "e7", "Click here")).unwrap_err();
    assert_eq!(e.code, STALE_REF);
    assert!(desk.marks().is_empty());
}

// T-LIV-19-3
#[test]
fn point_label_rules() {
    let eighty = "a".repeat(80);
    assert_eq!(point_label(&eighty).unwrap(), eighty);
    assert_eq!(point_label(&"a".repeat(81)).unwrap_err().code, TOO_LONG);
    assert_eq!(point_label("a\nb").unwrap_err().code, TOO_LONG);
    assert_eq!(point_label("Save\u{7} here").unwrap(), "Save here");
}
