// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the scripted desktop reads: its lines made safe and numbered, the
//! states it hands out, and the refusals every backend shares.

use super::script::{Fault, Held, Scene, Snap};
use crate::screen::geometry::reading_order;
use crate::screen::lines::{format_line, parse_line, Line};
use crate::screen::{AppRef, Permit, ScreenView, ViewSource};
use crate::watch::{is_excluded, Overlay};
use crate::{SenseError, SenseResult};
use harness_core::kits::computer_errors::{
    EXCLUDED_APP, NO_APP, PRIVATE_WINDOW, PROTECTED_APP, STALE_REF,
};
use harness_core::senses::errors::{SENSES_NOT_PERMITTED, SENSES_UNAVAILABLE};
use harness_core::SessionId;

/// The roles whose elements can take an action, and so get a ref.
const ACTING: &[&str] = &[
    "button", "link", "textbox", "checkbox", "radio", "switch", "slider", "combobox", "row",
    "cell", "tab", "menuitem", "popup",
];

/// A scripted line as a well-behaved backend writes it: a line that
/// parses is taken as it is; any other is its role and, as its name,
/// everything between its first and last quote, escaped when written.
pub(crate) fn normal(raw: &str) -> Line {
    if let Some(l) = parse_line(raw) {
        return l;
    }
    let body = raw.trim_start_matches(' ');
    let depth = (raw.len() - body.len()) / 2;
    let (role, rest) = body.split_once(' ').unwrap_or((body, ""));
    let name = match (rest.find('"'), rest.rfind('"')) {
        (Some(a), Some(b)) if b > a => Some(rest[a + 1..b].to_owned()),
        _ => None,
    };
    Line {
        depth,
        role: if crate::screen::lists::ROLES.contains(&role) {
            role.into()
        } else {
            "other".into()
        },
        name,
        value: None,
        states: Vec::new(),
        r#ref: None,
    }
}

/// Whether an element of this line can take an action.
pub(crate) fn acts(l: &Line) -> bool {
    let off = l.states.iter().any(|s| s == "disabled" || s == "secure");
    ACTING.contains(&l.role.as_str()) && !off
}

/// The line text an element is matched against by the knobs: its line
/// without indent and ref, as scripted.
pub(crate) fn matches(raw: &str, knob: &str) -> bool {
    raw.trim_start().starts_with(knob)
}

pub(crate) fn refuse(code: &'static str, message: impl Into<String>) -> SenseError {
    SenseError::new(code, message)
}

pub(crate) fn stale() -> SenseError {
    refuse(STALE_REF, "Read the window again: it changed.")
}

/// A permission a call needs.
#[derive(Clone, Copy)]
pub(crate) enum Need {
    Access,
    Recording,
    Events,
}

/// The helper's reachability and one permission.
pub(crate) fn need(s: &Scene, need: Need) -> SenseResult<()> {
    if s.absent {
        return Err(refuse(
            SENSES_UNAVAILABLE,
            "The screen helper is not running.",
        ));
    }
    let p = s.permits();
    let (permit, name) = match need {
        Need::Access => (p.accessibility, "Accessibility"),
        Need::Recording => (p.screen_recording, "Screen recording"),
        Need::Events => (p.post_events, "Input events"),
    };
    match permit {
        Permit::Granted => Ok(()),
        Permit::Restart => Err(refuse(
            SENSES_NOT_PERMITTED,
            format!("{name} was allowed. Restart the screen helper for it to take effect."),
        )),
        _ => Err(refuse(
            SENSES_NOT_PERMITTED,
            format!("{name} is not allowed for the screen helper."),
        )),
    }
}

/// The window of an app that runs.
pub(crate) fn win<'a>(s: &'a Scene, app: &str) -> Option<&'a Held> {
    s.wins.iter().find(|h| h.win.app.id == app && h.running)
}

/// The excluded, protected and private refusals for reading `app`.
pub(crate) fn readable(s: &Scene, h: &Held) -> SenseResult<()> {
    let by_title = is_excluded(&h.win.app.id, &h.win.title, false, &s.excluded);
    if by_title && !s.has(Fault::ReadsExcluded) {
        return Err(refuse(
            EXCLUDED_APP,
            format!("{} is on the never-read list.", h.win.app.name),
        ));
    }
    if h.win.private {
        return Err(refuse(
            PRIVATE_WINDOW,
            "That window is private. It was not read.",
        ));
    }
    Ok(())
}

pub(crate) fn excluded(s: &Scene, id: &str) -> bool {
    is_excluded(id, "", false, &s.excluded)
}

pub(crate) fn protected(s: &Scene, id: &str) -> SenseResult<()> {
    let listed = crate::screen::lists::listed(crate::screen::lists::PROTECTED_APPS, id);
    match listed || s.protected.iter().any(|p| p == id) {
        true => Err(refuse(
            PROTECTED_APP,
            "That is a security prompt. It takes no input; the person must answer it.",
        )),
        false => Ok(()),
    }
}

/// The app to read: the one named, else the app in front, passing over
/// excluded apps and private windows, which are named in `skipped`.
pub(crate) fn pick<'a>(s: &'a Scene, app: Option<&str>) -> SenseResult<(&'a Held, Vec<String>)> {
    if let Some(id) = app {
        let h = s
            .wins
            .iter()
            .find(|h| h.win.app.id.eq_ignore_ascii_case(id));
        let Some(h) = h.filter(|h| h.running) else {
            let name = h.map_or(id, |h| h.win.app.name.as_str());
            return Err(refuse(NO_APP, format!("{name} has no window on screen.")));
        };
        readable(s, h)?;
        return Ok((h, Vec::new()));
    }
    let mut skipped = Vec::new();
    let front = s.wins.iter().filter(|h| h.win.app.id == s.front);
    for h in front.chain(s.wins.iter().filter(|h| h.win.app.id != s.front)) {
        if !h.running {
            continue;
        }
        match readable(s, h) {
            Ok(()) => return Ok((h, skipped)),
            Err(e) if e.code == EXCLUDED_APP => {
                skipped.push(format!("{} (excluded)", h.win.app.name))
            }
            Err(_) => skipped.push("a private window".into()),
        }
    }
    Err(refuse(NO_APP, "No app has a window on screen."))
}

/// A view of the app's window as it is now, under a new state.
pub(crate) fn read_now(
    s: &mut Scene,
    session: &SessionId,
    app: &str,
    skipped: Vec<String>,
) -> ScreenView {
    let state = {
        let n = s.next_state.entry(session.clone()).or_insert(0);
        *n += 1;
        *n
    };
    let shows_secret = s.has(Fault::ShowsSecret);
    let recording = s.permits().screen_recording == Permit::Granted;
    let h = win(s, app).cloned().expect("a running window");
    let mut refs = Vec::new();
    let mut lines = Vec::new();
    let mut overlay = Overlay::NotTaken;
    let source = match (&h.win.no_tree, recording) {
        (Some(boxes), true) => {
            let mut boxes = boxes.clone();
            overlay = match (&s.watch.overlay_fails, &s.watch.mark) {
                (Some(why), mark) => {
                    boxes.extend(mark.iter().map(|m| crate::screen::Recognised {
                        text: m.clone(),
                        x: 0,
                        y: 0,
                    }));
                    Overlay::NotExcluded(why.clone())
                }
                (None, _) => Overlay::Excluded,
            };
            let boxes = &boxes;
            for (n, i) in reading_order(boxes, 8).into_iter().enumerate() {
                let r = format!("o{}", n + 1);
                let name = Some(boxes[i].text.clone());
                let l = Line {
                    depth: 0,
                    role: "text".into(),
                    name,
                    value: None,
                    states: vec![],
                    r#ref: Some(r.clone()),
                };
                refs.push((
                    r,
                    i,
                    format_line(&Line {
                        r#ref: None,
                        ..l.clone()
                    }),
                ));
                lines.push(format_line(&l));
            }
            ViewSource::Recognised
        }
        _ => {
            for (i, raw) in h.win.lines.iter().enumerate() {
                let mut l = normal(raw);
                if l.states.iter().any(|x| x == "secure") && !shows_secret {
                    l.value = None;
                }
                if acts(&l) {
                    let r = format!("e{}", refs.len() + 1);
                    refs.push((r.clone(), i, raw.trim_start().to_owned()));
                    l.r#ref = Some(r);
                }
                lines.push(format_line(&l));
            }
            ViewSource::Tree
        }
    };
    let others = (s.wins.iter())
        .filter(|o| o.running && o.win.app.id != app && !excluded(s, &o.win.app.id))
        .map(|o| o.win.app.clone());
    let mut others: Vec<AppRef> = others.collect();
    others.dedup();
    let snap = Snap {
        app: app.into(),
        version: h.version,
        refs,
    };
    s.snaps.insert((session.clone(), state), snap);
    ScreenView {
        state,
        app: h.win.app.clone(),
        window: h.win.title.clone(),
        source,
        text: lines.join("\n"),
        others,
        partial: false,
        skipped,
        size: h.win.size,
        overlay,
    }
}
