// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an action's result says: the sentence of 6.8, the notes, and the
//! view part (a diff against the app's latest view, cut to the cap).

use super::card::point_words;
use super::text::{fitted, screen_text, view_body};
use crate::screen::diff::{diff, render};
use crate::screen::kit::Core;
use crate::screen::lines::{escape, parse_view, Caps};
use crate::screen::{
    Note, Permit, Route, ScreenActed, ScreenAction, ScreenTarget, ScreenView, Spot,
};
use harness_tools::ToolCtx;
use ScreenAction::*;

/// Where an action landed, as a sentence names it.
fn place(t: &ScreenTarget, point: Option<(u32, (u32, u32))>) -> String {
    match &t.ask.spot {
        Some(Spot::Element(_)) => t.label.split(" to ").next().unwrap_or("").to_owned(),
        Some(Spot::Point { .. }) => point_words(point.map(|p| p.0), point.map(|p| p.1)),
        None => escape(&t.app.name),
    }
}

/// The sentence of one action that ran; `None` when a note says it instead.
pub(super) fn sentence(
    t: &ScreenTarget,
    acted: &ScreenActed,
    point: Option<(u32, (u32, u32))>,
) -> Option<String> {
    let app = escape(&t.app.name);
    let at = place(t, point);
    let route = acted.route.words();
    let text = &t.ask.text;
    let saving = acted.notes.contains(&Note::SaveDialog);
    Some(match t.ask.action {
        Click => format!("Clicked {at} ({route})."),
        DoubleClick => format!("Double-clicked {at} ({route})."),
        RightClick => format!("Right-clicked {at} ({route})."),
        MiddleClick => format!("Middle-clicked {at} ({route})."),
        Type => {
            let n = text.chars().count();
            let into = if t.ask.spot.is_some() { "into" } else { "in" };
            format!("Typed {n} characters {into} {at} ({route}).")
        }
        Set => format!("Set {at} to \"{}\" ({route}).", escape(text)),
        Key => format!("Pressed {text} in {at} ({route})."),
        Select => format!("Selected \"{}\" in {at} ({route}).", escape(text)),
        Scroll if text.is_empty() => format!("Scrolled {at} into view ({route})."),
        Scroll => format!("Scrolled {text} in {at} ({route})."),
        Drag => {
            let end = t
                .label
                .split_once(" to ")
                .map_or("the point".to_owned(), |(_, e)| e.to_owned());
            format!("Dragged {at} to {end} ({route}).")
        }
        Menu => format!("Chose {} in {app} ({route}).", escape(text)),
        Open if acted.route == Route::Element && t.ask.state == 0 => {
            format!("Opened {app} (in the background).")
        }
        Open => format!("Opened {app} ({route})."),
        Focus => format!("Brought {app} to the front."),
        Quit if saving => return None,
        Quit => format!("{app} quit."),
        Resize => format!("Resized {app} \"{}\" to {text}.", escape(&t.window)),
    })
}

/// One line per note, in the order the backend gave them.
pub(super) fn notes(t: &ScreenTarget, notes: &[Note]) -> Vec<String> {
    let line = |n: &Note| match n {
        Note::LineBreaksLeftOut => {
            "Line breaks were left out; use key return to submit.".to_owned()
        }
        Note::PasteNotTaken => {
            "The paste was sent but not taken. Read the window before trying again.".into()
        }
        Note::ClipboardLeft => {
            "The clipboard was changed by another app and was left as it is.".into()
        }
        Note::FieldShows(s) => format!("The field shows: \"{}\"", escape(s)),
        Note::Refound => "(found again after the window changed)".into(),
        Note::SaveDialog => format!("{} is asking whether to save.", escape(&t.app.name)),
        Note::Scrolled(s) => format!("Moved {}.", escape(s)),
    };
    notes.iter().map(line).collect()
}

/// The view part after an action, against the view kept before it, which
/// the new view then replaces. Cut by `fit`; the lines above it never are.
pub(super) async fn view_part(
    core: &Core,
    cx: &ToolCtx,
    before: Option<&ScreenView>,
    after: Option<&ScreenView>,
) -> String {
    let Some(view) = after else {
        return String::new();
    };
    let (lines, _) = parse_view(&view.text);
    let old = before.filter(|b| b.app.id == view.app.id && b.window == view.window);
    let old_lines = old.map(|b| parse_view(&b.text).0);
    core.desks
        .with(&cx.session, |d| d.keep(view.clone(), lines.clone()));
    let d = diff(old_lines.as_deref(), &lines);
    if d.is_empty() && !d.whole {
        return "Nothing changed on screen.".into();
    }
    let body = match d.whole {
        false => render(&d, &escape(&view.app.name), &escape(&view.window)),
        true => {
            let recording = core.desktop.status().screen_recording == Permit::Granted;
            let (b, _) = view_body(view, &lines, None, Caps::of(cx.result_cap), recording);
            let (head, rest) = b.split_once('\n').unwrap_or((&b, ""));
            format!("{head}\n(whole window)\n{rest}")
                .trim_end()
                .to_owned()
        }
    };
    fitted(core, cx, screen_text(&body).0).await.0
}
