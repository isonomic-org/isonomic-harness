// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the scripted desktop does when acting, listing and using the
//! clipboard: the backend half of the rules every desktop follows.

use harness_core::kits::computer_errors::{BLOCKED_KEY, INTERRUPTED, SECRET_CLIP, STALE_REF};
use harness_core::{CallId, SessionId};
use harness_senses::screen::contract::{wait, Bench, KEYS, NOTES};
use harness_senses::screen::fake::{Effect, ScriptedDesktop};
use harness_senses::screen::*;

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

/// The start scene with no armed stop, and its first view.
fn start() -> (ScriptedDesktop, SessionId, ScreenView) {
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    let desk = desk.interrupt_at(usize::MAX);
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    (desk, s, view)
}

// T-CMP-16-4
#[test]
fn act_after_window_change_is_refused() {
    let (desk, s, view) = start();
    let at = wait(desk.target(&ask(&s, view.state, ScreenAction::Click, e("e1"), ""))).unwrap();
    assert_eq!(at.label, "button \"New\"");
    assert_eq!(at.route, Route::Element);
    desk.change_window();
    assert_eq!(wait(desk.act(&at)).unwrap_err().code, STALE_REF);
    assert!(desk.sent().is_empty());
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    let title = ask(&s, view.state, ScreenAction::Set, e("e1"), "Bread");
    let at = wait(desk.target(&title)).unwrap();
    assert_eq!(at.label, "textbox \"Title\"");
    desk.change(
        NOTES,
        vec![
            "text \"moved\"".into(),
            "textbox \"Title\" = \"Milk\"".into(),
        ],
    );
    let acted = wait(desk.act(&at)).unwrap();
    assert_eq!(acted.notes, vec![Note::Refound]);
    assert_eq!(
        desk.value(NOTES, "textbox \"Title\"").as_deref(),
        Some("Bread")
    );
}

// T-CMP-18-2
#[test]
fn drag_never_leaves_a_button_held() {
    let (desk, s, view) = start();
    let mut drag = ask(&s, view.state, ScreenAction::Drag, e("e1"), "");
    drag.to = Some(Spot::Point { x: 300.0, y: 200.0 });
    let at = wait(desk.target(&drag)).unwrap();
    wait(desk.act(&at)).unwrap();
    assert!(desk.held().is_empty());
    let desk = desk.interrupt_at(5);
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    drag.state = view.state;
    let at = wait(desk.target(&drag)).unwrap();
    assert_eq!(wait(desk.act(&at)).unwrap_err().code, INTERRUPTED);
    assert!(desk.held().is_empty());
}

// T-CMP-20-3
#[test]
fn paste_route_restores_the_clipboard() {
    let (desk, s, _) = start();
    let desk = desk.paste_only("textbox \"Title\"");
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    let at = wait(desk.target(&ask(&s, view.state, ScreenAction::Type, e("e2"), "Eggs"))).unwrap();
    assert_eq!(at.route, Route::Paste);
    let acted = wait(desk.act(&at)).unwrap();
    assert_eq!(acted.route, Route::Paste);
    assert_eq!(desk.clipboard_now(), Clip::Text("old".into()));
    assert_eq!(
        desk.value(NOTES, "textbox \"Title\"").as_deref(),
        Some("Eggs")
    );
}

// T-CMP-21-2
#[test]
fn blocked_chord_is_refused_in_every_spelling() {
    let (desk, s, view) = start();
    let spellings = [
        "cmd+ctrl+q",
        "ctrl+cmd+q",
        "control-command-Q",
        "cmd+ctrl+shift+q",
        "cmd+tab",
        "Shift+Cmd+3",
    ];
    for chord in spellings {
        let e =
            wait(desk.target(&ask(&s, view.state, ScreenAction::Key, None, chord))).unwrap_err();
        assert_eq!(e.code, BLOCKED_KEY, "{chord}");
    }
    assert!(wait(desk.target(&ask(&s, view.state, ScreenAction::Key, None, "cmd+q"))).is_ok());
    assert!(desk.sent().is_empty());
}

// T-CMP-22-3
#[test]
fn excluded_app_lists_by_name_only() {
    let (desk, s, _) = start();
    for app in [None, Some(KEYS)] {
        let apps = wait(desk.apps(&s, app)).unwrap();
        let keys = apps.iter().find(|a| a.app.id == KEYS).unwrap();
        assert!(keys.excluded);
        assert!(keys.windows.is_empty());
    }
    let apps = wait(desk.apps(&s, None)).unwrap();
    assert!(apps[0].front);
    assert_eq!(apps[0].windows[0].title, "Shopping");
}

// T-CMP-23-3
#[test]
fn quit_with_unsaved_changes_reports_dialog() {
    let (desk, s, _) = start();
    let dialog = vec!["sheet \"Save changes?\"".into(), "  button \"Save\"".into()];
    let desk = desk.effect(
        NOTES,
        "Notes",
        ScreenAction::Quit,
        Effect::SaveDialog(dialog),
    );
    let mut quit = ask(&s, 0, ScreenAction::Quit, None, "Notes");
    quit.app = Some(AppRef {
        id: NOTES.into(),
        name: "Notes".into(),
    });
    let at = wait(desk.target(&quit)).unwrap();
    let acted = wait(desk.act(&at)).unwrap();
    assert_eq!(acted.notes, vec![Note::SaveDialog]);
    assert!(acted.view.unwrap().text.contains("Save changes?"));
    assert!(desk.running(NOTES));
}

// T-CMP-24-1
#[test]
fn concealed_clipboard_entry_is_never_returned() {
    let (desk, s, _) = start();
    desk.conceal_clipboard("4111 1111 1111 1111");
    let e = wait(desk.clip_read(&s)).unwrap_err();
    assert_eq!(e.code, SECRET_CLIP);
    assert!(!e.message.contains("4111"));
    assert!(!e.message.contains("19"));
}

// T-CMP-24-4
#[test]
fn restore_returns_the_entry_before_the_first_write() {
    let (desk, s, _) = start();
    wait(desk.clip_write(&s, "first")).unwrap();
    wait(desk.clip_write(&s, "second")).unwrap();
    assert_eq!(
        wait(desk.clip_read(&s)).unwrap(),
        Clip::Text("second".into())
    );
    assert!(wait(desk.clip_restore(&s)).unwrap());
    assert_eq!(desk.clipboard_now(), Clip::Text("old".into()));
    assert!(!wait(desk.clip_restore(&s)).unwrap());
}

// T-CMP-28-2
#[test]
fn own_escape_key_is_not_an_interruption() {
    let desk = ScriptedDesktop::new();
    let s = desk.reset();
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    let at = wait(desk.target(&ask(&s, view.state, ScreenAction::Key, None, "escape"))).unwrap();
    let acted = wait(desk.act(&at)).unwrap();
    assert!(!acted.view.unwrap().text.contains("Close"));
    let view = wait(desk.read(&s, Some(NOTES))).unwrap();
    let at = wait(desk.target(&ask(&s, view.state, ScreenAction::Click, e("e1"), ""))).unwrap();
    assert_eq!(wait(desk.act(&at)).unwrap_err().code, INTERRUPTED);
    assert!(desk.held().is_empty());
    assert_eq!(desk.sent().len(), 1);
}

// T-CMP-29-1
#[test]
fn point_changes_nothing() {
    let (desk, s, view) = start();
    let pointed = wait(desk.point(&s, view.state, "e1", "button \"New\"")).unwrap();
    assert_eq!(pointed.label, "button \"New\"");
    assert!(pointed.shown);
    assert_eq!(desk.marks(), vec!["button \"New\"".to_owned()]);
    let again = wait(desk.read(&s, Some(NOTES))).unwrap();
    assert_eq!(again.text, view.text);
    assert!(desk.sent().is_empty());
    assert_eq!(desk.front_app(), NOTES);
}
