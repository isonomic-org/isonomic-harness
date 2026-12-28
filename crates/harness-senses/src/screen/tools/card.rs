// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the approval card of an action shows: its items in the order of
//! the plan's table, the warnings, and whether it sends.

use crate::screen::lines::escape;
use crate::screen::lists::SEND_WORDS;
use crate::screen::{AppRef, Front, Route, ScreenAction, ScreenTarget, Spot};
use harness_core::access::PreviewItem;
use ScreenAction::*;

/// Whether an action sends or submits (rule 26.5): the backend says so, or
/// a word of the label is a word of `SEND_WORDS`. Words are runs of
/// letters and digits, compared in lower case.
pub fn sends(t: &ScreenTarget) -> bool {
    let words = t.label.split(|c: char| !c.is_alphanumeric());
    t.sends
        || words
            .map(str::to_lowercase)
            .any(|w| SEND_WORDS.contains(&w.as_str()))
}

/// The warnings of a card, in the order of rule 26.4.
pub fn warnings(t: &ScreenTarget, last_acted: Option<&AppRef>) -> Vec<&'static str> {
    let mut out = Vec::new();
    if t.code_app {
        out.push("This app can run commands.");
    }
    if sends(t) {
        out.push("This sends or submits.");
    }
    if last_acted.is_some_and(|a| a.id != t.app.id) {
        out.push("This is a different app from the last action.");
    }
    if t.person_used {
        out.push("You used this window since it was read.");
    }
    if t.ask.action == Quit {
        out.push("Unsaved changes may be lost if you then choose not to save.");
    }
    out
}

/// Whether the action may bring its app to the front.
fn may_front(t: &ScreenTarget) -> bool {
    matches!(t.route, Route::Background | Route::Front) && t.ask.front == Front::Ask
}

/// The words of the `Action` item.
fn action_words(t: &ScreenTarget) -> String {
    let app = escape(&t.app.name);
    match t.ask.action {
        Click => "Click".into(),
        DoubleClick => "Double click".into(),
        RightClick => "Right click".into(),
        MiddleClick => "Middle click".into(),
        Type => "Type".into(),
        Set => "Set value".into(),
        Key => "Press key".into(),
        Select => "Select".into(),
        Scroll => "Scroll".into(),
        Drag => "Drag".into(),
        Menu => "Choose menu item".into(),
        Open => format!("Open {app}"),
        Focus => format!("Bring {app} to the front"),
        Quit => format!("Quit {app}"),
        Resize => format!("Resize {app} to {}", t.ask.text),
    }
}

/// The route as the card says it.
fn route_words(t: &ScreenTarget) -> &'static str {
    match t.route {
        _ if may_front(t) => "may bring the app to the front",
        Route::Background | Route::Front => "by events, in the background",
        r => r.words(),
    }
}

/// A point as the card and the sentence write it.
pub(crate) fn point_words(picture: Option<u32>, at: Option<(u32, u32)>) -> String {
    match (picture, at) {
        (Some(p), Some((x, y))) => format!("at {x},{y} in picture p{p}"),
        _ => "at a point".into(),
    }
}

/// The preview items of one resolved action (rule 26.3).
pub fn preview(t: &ScreenTarget, picture: Option<u32>, at: Option<(u32, u32)>) -> Vec<PreviewItem> {
    let a = t.ask.action;
    let on_app = matches!(a, Open | Focus | Quit | Resize);
    let mut out = vec![PreviewItem::new(
        "App",
        &format!("{} ({})", escape(&t.app.name), t.app.id),
    )];
    if !matches!(a, Open | Focus | Quit) {
        out.push(PreviewItem::new("Window", &escape(&t.window)));
    }
    let (start, end) = match t.label.split_once(" to ") {
        Some((s, e)) if a == Drag => (s.to_owned(), Some(e.to_owned())),
        _ => (t.label.clone(), None),
    };
    match &t.ask.spot {
        Some(Spot::Element(_)) => out.push(PreviewItem::new("Element", &start)),
        Some(Spot::Point { .. }) => out.push(PreviewItem::new("Point", &point_words(picture, at))),
        None => {}
    }
    if a == Drag {
        let to = end.unwrap_or_else(|| format!("a point in picture p{}", picture.unwrap_or(0)));
        out.push(PreviewItem::new("To", &to));
    }
    out.push(PreviewItem::new("Action", &action_words(t)));
    if !on_app && !t.ask.text.is_empty() {
        out.push(PreviewItem::new("Text", &t.ask.text));
    }
    if !on_app {
        out.push(PreviewItem::new("Route", route_words(t)));
    }
    out
}

/// The warning items of a card, with the front warning after the second
/// rule's place when the route may bring the app to the front.
pub(crate) fn warning_items(t: &ScreenTarget, last_acted: Option<&AppRef>) -> Vec<String> {
    let mut out: Vec<String> = warnings(t, last_acted)
        .into_iter()
        .map(str::to_owned)
        .collect();
    if may_front(t) {
        let at = usize::from(t.code_app) + usize::from(sends(t));
        out.insert(
            at,
            format!("This may bring {} to the front.", escape(&t.app.name)),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_core::{CallId, SessionId};

    fn target(label: &str) -> ScreenTarget {
        let ask = crate::screen::ScreenAsk {
            session: SessionId::new("ses_1"),
            call: CallId::new("call_1"),
            state: 1,
            app: None,
            action: Click,
            spot: Some(Spot::Element("e1".into())),
            text: String::new(),
            to: None,
            front: Front::Ask,
            batch: None,
        };
        let app = AppRef {
            id: "org.example.mail".into(),
            name: "Mail".into(),
        };
        ScreenTarget {
            ask,
            app,
            window: "Inbox".into(),
            label: label.into(),
            sends: false,
            code_app: false,
            person_used: false,
            route: Route::Element,
        }
    }

    // T-CMP-26-2
    #[test]
    fn send_warning_matches_whole_words() {
        for label in [
            "button \"Send\"",
            "button \"Pay now\"",
            "menuitem \"Delete-all\"",
            "button \"SUBMIT\"",
        ] {
            assert!(sends(&target(label)), "{label}");
            assert_eq!(
                warnings(&target(label), None),
                vec!["This sends or submits."]
            );
        }
        for label in [
            "textbox \"Sender name\"",
            "button \"Display\"",
            "link \"Payments\"",
            "button \"Resend later\"",
        ] {
            assert!(!sends(&target(label)), "{label}");
        }
        let mut t = target("button \"OK\"");
        t.sends = true;
        assert!(sends(&t));
        let other = AppRef {
            id: "org.example.notes".into(),
            name: "Notes".into(),
        };
        let w = warnings(&target("button \"OK\""), Some(&other));
        assert_eq!(w, vec!["This is a different app from the last action."]);
    }
}
