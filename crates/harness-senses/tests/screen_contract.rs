// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen suite over the scripted desktop, its canaries, and what the
//! fake does when reading.

use harness_core::kits::computer_errors::{EXCLUDED_APP, OUT_OF_BOUNDS, SECRET_FIELD, STALE_REF};
use harness_core::senses::errors::SENSES_NOT_PERMITTED;
use harness_core::{CallId, SessionId};
use harness_senses::screen::contract::{run, wait, Bench, Outcome, KEYS, NOTES};
use harness_senses::screen::fake::{Fault, ScriptedDesktop, Win};
use harness_senses::screen::geometry::scaled;
use harness_senses::screen::*;

mod support;

fn ask(
    s: &SessionId,
    state: u64,
    action: ScreenAction,
    spot: Option<Spot>,
    text: &str,
) -> ScreenAsk {
    ScreenAsk {
        session: s.clone(),
        call: CallId::new("call_1"),
        state,
        app: None,
        action,
        spot,
        text: text.into(),
        to: None,
        front: Front::Never,
        batch: None,
    }
}

fn e(r: &str) -> Option<Spot> {
    Some(Spot::Element(r.into()))
}

// T-CMP-01-1
#[test]
fn scripted_desktop_passes_screen_contract() {
    let desk = ScriptedDesktop::new();
    let report = wait(run(&desk));
    assert_eq!(report.backend, "host");
    assert_eq!(report.passed(), 14, "{:?}", report.checks);
    assert!(report.complete());
    assert_eq!(report.checks.len(), CHECK_COUNT);
    let cell = ScriptedDesktop::new().backend_cell();
    let report = wait(run(&cell));
    assert_eq!(report.backend, "cell");
    assert!(report.complete(), "{:?}", report.checks);
    assert!(matches!(report.checks[9].outcome, Outcome::Skipped(_)));
}

const CHECK_COUNT: usize = 14;

// T-CMP-01-2
#[test]
fn canary_that_keeps_refs_fails_check_5() {
    let desk = ScriptedDesktop::new().fault(Fault::KeepsRefs);
    let report = wait(run(&desk));
    assert_eq!(report.failed(), vec![5], "{:?}", report.checks);
    assert!(!report.complete());
}

#[test]
fn each_canary_fails_its_check() {
    for (fault, check) in [
        (Fault::ShowsSecret, 4),
        (Fault::ReadsExcluded, 7),
        (Fault::LeaksClip, 14),
    ] {
        let report = wait(run(&ScriptedDesktop::new().fault(fault)));
        assert_eq!(
            report.failed(),
            vec![check],
            "{fault:?}: {:?}",
            report.checks
        );
    }
}

// T-CMP-01-4
#[test]
fn forget_makes_resolved_targets_stale() {
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    let at = wait(desk.target(&ask(&s, view.state, ScreenAction::Click, e("e1"), ""))).unwrap();
    wait(desk.forget(std::slice::from_ref(&s)));
    assert_eq!(wait(desk.act(&at)).unwrap_err().code, STALE_REF);
    assert!(desk.sent().is_empty());
}

// T-CMP-03-1
#[test]
fn missing_accessibility_refuses_read_and_act() {
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    let at = wait(desk.target(&ask(&s, view.state, ScreenAction::Click, e("e1"), ""))).unwrap();
    let denied = DeskStatus {
        accessibility: Permit::Denied,
        screen_recording: Permit::Granted,
        post_events: Permit::Granted,
    };
    desk.set_permits(denied);
    let read = wait(desk.read(&s, Some(NOTES))).unwrap_err();
    assert_eq!(read.code, SENSES_NOT_PERMITTED);
    assert!(read.message.contains("Accessibility"));
    assert_eq!(wait(desk.act(&at)).unwrap_err().code, SENSES_NOT_PERMITTED);
    assert!(desk.sent().is_empty());
    assert_eq!(desk.status().accessibility, Permit::Denied);
}

// T-CMP-05-1
#[test]
fn ref_of_earlier_state_is_refused() {
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    let first = wait(desk.read(&s, Some(NOTES))).unwrap();
    desk.change_window();
    let second = wait(desk.read(&s, Some(NOTES))).unwrap();
    assert!(second.state > first.state);
    let old = ask(&s, first.state, ScreenAction::Click, e("e1"), "");
    assert_eq!(wait(desk.target(&old)).unwrap_err().code, STALE_REF);
    let new = ask(&s, second.state, ScreenAction::Click, e("e1"), "");
    assert!(wait(desk.target(&new)).is_ok());
}

// T-CMP-08-1
#[test]
fn window_without_tree_reads_as_recognised() {
    let app = AppRef {
        id: "org.example.canvas".into(),
        name: "Canvas".into(),
    };
    let mut win = Win::new(app, "Board", &[]);
    let boxes = [("World", 200, 12), ("Hello", 10, 10), ("Below", 10, 60)];
    let boxes = boxes.map(|(t, x, y)| Recognised {
        text: t.into(),
        x,
        y,
    });
    win.no_tree = Some(boxes.to_vec());
    let desk = ScriptedDesktop::new().window(win);
    let s = SessionId::new("ses_1");
    let view = wait(desk.read(&s, None)).unwrap();
    assert_eq!(view.source, ViewSource::Recognised);
    let want = "text \"Hello\" [ref=o1]\ntext \"World\" [ref=o2]\ntext \"Below\" [ref=o3]";
    assert_eq!(view.text, want);
    assert!(desk.blobs(&s).is_empty());
    let drag = ask(&s, view.state, ScreenAction::Type, e("o1"), "x");
    assert!(wait(desk.target(&drag)).is_err());
}

// T-CMP-09-1
#[test]
fn excluded_app_is_never_read_in_any_spelling() {
    // Through the tools, by the names the model writes.
    let keys = Win::new(
        support::app(KEYS, "Keys"),
        "Bank login",
        &["textbox \"User\""],
    );
    let b = support::bed(support::scene().window(keys).excluded(KEYS));
    for written in ["Keys", "keys", "KEYS.app", "org.example.keys"] {
        for tool in ["screen_read", "screen_look"] {
            let done = b.run(tool, support::input(&[("app", support::s(written))]));
            assert_eq!(support::code(&done), Some(EXCLUDED_APP), "{tool} {written}");
            assert!(!support::text(&done).contains("Bank login"), "{written}");
            assert!(
                done.content.len() == 1,
                "{tool} {written}: no view, no picture"
            );
        }
    }
    // And at the backend, by identifier in any case.
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    for id in ["org.example.keys", "ORG.EXAMPLE.KEYS", "Org.Example.Keys"] {
        let e = wait(desk.read(&s, Some(id))).unwrap_err();
        assert_eq!(e.code, EXCLUDED_APP);
        assert!(!e.message.contains("Bank login"));
        let p = wait(Desktop::picture(
            &desk,
            &s,
            &PictureAsk::window(Some(id.into()), 1280),
        ))
        .unwrap_err();
        assert_eq!(p.code, EXCLUDED_APP);
    }
    let desk = desk.front("org.example.keys");
    let view = wait(desk.read(&s, None)).unwrap();
    assert_eq!(view.app.id, NOTES);
    assert_eq!(view.skipped, vec!["Keys (excluded)".to_owned()]);
}

// T-CMP-09-2
#[test]
fn secure_field_shows_no_value_and_takes_no_text() {
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    assert!(view
        .text
        .contains("textbox \"Password\" (focused) (secure)\n"));
    assert!(!view.text.contains("hunter2"));
    for action in [ScreenAction::Type, ScreenAction::Set] {
        let e = wait(desk.target(&ask(&s, view.state, action, None, "x"))).unwrap_err();
        assert_eq!(e.code, SECRET_FIELD);
    }
    assert!(desk.sent().is_empty());
}

// T-CMP-10-2
#[test]
fn picture_size_matches_scale() {
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    for edge in [768, 1280, 4000] {
        let p = wait(Desktop::picture(
            &desk,
            &s,
            &PictureAsk::window(Some(NOTES.into()), edge),
        ))
        .unwrap();
        let (w, h, scale) = scaled((1600, 1200), edge);
        assert_eq!((p.width, p.height), (w, h));
        assert_eq!(p.scale, scale);
        assert!(p.width.max(p.height) <= edge);
        assert_eq!(p.window_size, (800, 600));
    }
    assert_eq!(desk.blobs(&s).len(), 3);
}

// T-CMP-14-2
#[test]
fn region_outside_picture_is_refused() {
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    let p = wait(Desktop::picture(
        &desk,
        &s,
        &PictureAsk::window(Some(NOTES.into()), 1280),
    ))
    .unwrap();
    let past = Region {
        x: p.width - 10,
        y: 0,
        w: 16,
        h: 16,
    };
    let ask = PictureAsk::region(NOTES.into(), past, (p.width, p.height), 1280);
    assert_eq!(
        wait(Desktop::picture(&desk, &s, &ask)).unwrap_err().code,
        OUT_OF_BOUNDS
    );
    let inside = Region {
        x: 0,
        y: 0,
        w: 100,
        h: 50,
    };
    let ask = PictureAsk::region(NOTES.into(), inside, (p.width, p.height), 1280);
    let r = wait(Desktop::picture(&desk, &s, &ask)).unwrap();
    assert_eq!((r.width, r.height), (125, 62));
}
