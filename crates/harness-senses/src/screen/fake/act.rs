// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the scripted desktop resolves and runs an action: the refusals in
//! the order of `target`, the state check with its re-find by identity,
//! the background-then-front ladder with the quiet-input gate, the
//! person's stop, and what an action does to the window.

use super::script::{Effect, Fault, Held, Scene, Sent};
use super::view::{excluded, matches, need, normal, protected, read_now, refuse, stale, win, Need};
use super::ScriptedDesktop;
use crate::screen::keys::{blocked, parse_chord};
use crate::screen::lines::{format_line, Line};
use crate::screen::lists::{listed, CODE_APPS};
use crate::screen::steps::is_click;
use crate::screen::*;
use crate::SenseResult;
use harness_core::kits::computer_errors::{
    BLOCKED_KEY, BUSY_PERSON, CANNOT, EXCLUDED_APP, INTERRUPTED, NEEDS_FRONT, NOT_FOUND, NO_APP,
    OUT_OF_BOUNDS, SECRET_FIELD,
};
use harness_core::senses::errors::SENSES_UNAVAILABLE;

/// The element an action lands on: its line index and the line as written.
type Found = Option<(usize, String)>;

fn label_of(raw: &str) -> String {
    let l = normal(raw);
    format_line(&Line {
        depth: 0,
        value: None,
        states: Vec::new(),
        r#ref: None,
        ..l
    })
}

/// The element of a ref in a state; re-found by role and name when the
/// window changed, and only when exactly one line matches.
fn element(s: &Scene, ask: &ScreenAsk, r: &str, keep: bool) -> SenseResult<(Found, bool)> {
    let snap = s
        .snaps
        .get(&(ask.session.clone(), ask.state))
        .ok_or_else(stale)?;
    let h = win(s, &snap.app).ok_or_else(stale)?;
    let (_, idx, raw) = snap
        .refs
        .iter()
        .find(|(x, _, _)| x == r)
        .ok_or_else(stale)?;
    if h.version == snap.version || keep {
        return Ok((Some((*idx, raw.clone())), false));
    }
    let want = normal(raw);
    let same = |l: &&String| {
        let n = normal(l);
        n.role == want.role && n.name == want.name
    };
    let hits: Vec<(usize, &String)> = h
        .win
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| same(l))
        .collect();
    match hits.as_slice() {
        [(i, l)] => Ok((Some((*i, l.trim_start().to_owned())), true)),
        _ => Err(stale()),
    }
}

/// The window of a step with no element is the one its state read. A
/// later step of a batch has nothing to find again: the window is the one
/// the batch began in (rule 30.5).
fn same_window(s: &Scene, ask: &ScreenAsk) -> SenseResult<()> {
    let snap = s
        .snaps
        .get(&(ask.session.clone(), ask.state))
        .ok_or_else(stale)?;
    let later = ask.batch.is_some_and(|(n, _)| n > 1);
    match win(s, &snap.app) {
        Some(h) if h.version == snap.version || later => Ok(()),
        _ => Err(stale()),
    }
}

fn app_of(s: &Scene, ask: &ScreenAsk) -> SenseResult<AppRef> {
    if let Some(a) = &ask.app {
        return Ok(a.clone());
    }
    let snap = s
        .snaps
        .get(&(ask.session.clone(), ask.state))
        .ok_or_else(stale)?;
    win(s, &snap.app)
        .map(|h| h.win.app.clone())
        .ok_or_else(stale)
}

/// The field that has the keyboard: the focused line, else the first textbox.
fn focused(h: &Held) -> Found {
    let lines = h.win.lines.iter().enumerate();
    let hit = lines
        .clone()
        .find(|(_, l)| normal(l).states.iter().any(|x| x == "focused"));
    let hit = hit.or_else(|| lines.clone().find(|(_, l)| normal(l).role == "textbox"));
    hit.map(|(i, l)| (i, l.trim_start().to_owned()))
}

impl ScriptedDesktop {
    pub(super) fn resolve(&self, ask: &ScreenAsk) -> SenseResult<ScreenTarget> {
        let mut s = self.lock();
        *s.calls.entry("target").or_default() += 1;
        need(&s, Need::Access)?;
        let app = app_of(&s, ask)?;
        if excluded(&s, &app.id) {
            return Err(refuse(
                EXCLUDED_APP,
                format!("{} is on the never-read list.", app.name),
            ));
        }
        protected(&s, &app.id)?;
        let running = win(&s, &app.id).cloned();
        let on_app = ask.state == 0;
        if on_app && running.is_none() && ask.action != ScreenAction::Open {
            return Err(refuse(
                NO_APP,
                format!("{} has no window on screen.", app.name),
            ));
        }
        let keep = s.has(Fault::KeepsRefs);
        let mut found: Found = None;
        if let Some(Spot::Element(r)) = &ask.spot {
            found = element(&s, ask, r, keep)?.0;
        } else if !on_app && !keep {
            same_window(&s, ask)?;
        }
        let writes = matches!(ask.action, ScreenAction::Type | ScreenAction::Set);
        if found.is_none() && writes && ask.spot.is_none() {
            found = running.as_ref().and_then(focused);
        }
        let line = found.as_ref().map(|(_, l)| normal(l));
        let secure = line
            .as_ref()
            .is_some_and(|l| l.states.iter().any(|x| x == "secure"));
        if writes && secure {
            return Err(refuse(
                SECRET_FIELD,
                "That is a password field. Nothing was typed.",
            ));
        }
        if s.secure_input && (writes || ask.action == ScreenAction::Key) {
            return Err(refuse(
                SECRET_FIELD,
                "A password field has the keyboard. Nothing was sent.",
            ));
        }
        let label = found.as_ref().map(|(_, l)| label_of(l)).unwrap_or_default();
        if line
            .as_ref()
            .is_some_and(|l| l.states.iter().any(|x| x == "disabled"))
        {
            return Err(refuse(CANNOT, format!("{label} is disabled.")));
        }
        let o_ref = matches!(&ask.spot, Some(Spot::Element(r)) if r.starts_with('o'));
        if o_ref && !is_click(ask.action) {
            return Err(refuse(CANNOT, "Recognised text can only be clicked."));
        }
        if ask.action == ScreenAction::Key {
            if let Ok(c) = parse_chord(&ask.text) {
                if blocked(&c) {
                    return Err(refuse(
                        BLOCKED_KEY,
                        format!("{} is never sent.", c.canonical()),
                    ));
                }
            }
        }
        let size = running.as_ref().map_or((0, 0), |h| h.win.size);
        for spot in [&ask.spot, &ask.to] {
            if let Some(Spot::Point { x, y }) = spot {
                let out =
                    *x < 0.0 || *y < 0.0 || *x >= f64::from(size.0) || *y >= f64::from(size.1);
                if out {
                    let m = format!("{x},{y} is outside the window ({} by {}).", size.0, size.1);
                    return Err(refuse(OUT_OF_BOUNDS, m));
                }
            }
        }
        self.choices(&s, &app, ask, found.as_ref())?;
        let raw = found.as_ref().map(|(_, l)| l.as_str()).unwrap_or("");
        let point = matches!(ask.spot, Some(Spot::Point { .. }));
        let code_app = listed(CODE_APPS, &app.id) || s.code.contains(&app.id);
        let route = match ask.action {
            ScreenAction::Key => Route::Keys,
            _ if on_app => Route::Element,
            ScreenAction::Type if s.paste_only.iter().any(|p| matches(raw, p)) || code_app => {
                Route::Paste
            }
            _ if point || o_ref || s.no_action.iter().any(|p| matches(raw, p)) => Route::Background,
            _ => Route::Element,
        };
        let label = match (&ask.to, ask.action) {
            (Some(Spot::Element(r)), ScreenAction::Drag) => {
                let end = element(&s, ask, r, keep)?
                    .0
                    .map(|(_, l)| label_of(&l))
                    .unwrap_or_default();
                format!("{label} to {end}")
            }
            _ if on_app => app.name.clone(),
            _ => label,
        };
        let text_field = line.as_ref().is_some_and(|l| l.role == "textbox");
        Ok(ScreenTarget {
            ask: ask.clone(),
            window: running
                .as_ref()
                .map(|h| h.win.title.clone())
                .unwrap_or_default(),
            label,
            sends: ask.action == ScreenAction::Key && ask.text == "return" && text_field,
            code_app,
            person_used: s.person_used.contains(&app.id),
            route,
            app,
        })
    }

    /// The options of a popup and the items of a menu.
    fn choices(
        &self,
        s: &Scene,
        app: &AppRef,
        ask: &ScreenAsk,
        found: Option<&(usize, String)>,
    ) -> SenseResult<()> {
        match ask.action {
            ScreenAction::Select => {
                let raw = found.map(|(_, l)| l.as_str()).unwrap_or("");
                let opts = s
                    .options
                    .iter()
                    .find(|(l, _)| matches(raw, l))
                    .map(|o| o.1.clone());
                let opts = opts.unwrap_or_default();
                let hit = opts.iter().any(|o| o.eq_ignore_ascii_case(&ask.text));
                match hit {
                    true => Ok(()),
                    false => Err(refuse(
                        NOT_FOUND,
                        format!("No option \"{}\". Options: {}.", ask.text, opts.join(", ")),
                    )),
                }
            }
            ScreenAction::Menu => {
                let items = s
                    .menus
                    .iter()
                    .find(|(a, _)| *a == app.id)
                    .map(|m| m.1.clone());
                let items = items.unwrap_or_default();
                if items.iter().any(|i| i.eq_ignore_ascii_case(&ask.text)) {
                    return Ok(());
                }
                let top = ask.text.split(" > ").next().unwrap_or("");
                let under: Vec<&str> = (items.iter())
                    .filter_map(|i| i.strip_prefix(top).and_then(|r| r.strip_prefix(" > ")))
                    .collect();
                let last = ask.text.rsplit(" > ").next().unwrap_or("");
                let m = format!(
                    "No menu item \"{last}\" in {top}. Items: {}.",
                    under.join(", ")
                );
                Err(refuse(NOT_FOUND, m))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn run(&self, at: &ScreenTarget) -> SenseResult<ScreenActed> {
        let mut s = self.lock();
        *s.calls.entry("act").or_default() += 1;
        need(&s, Need::Access)?;
        need(&s, Need::Events)?;
        if s.no_border {
            return Err(refuse(
                SENSES_UNAVAILABLE,
                "The screen helper cannot show that it is acting.",
            ));
        }
        let front = s.front.clone();
        protected(&s, &front)?;
        let ask = &at.ask;
        let mut notes = Vec::new();
        let mut found: Found = None;
        if let Some(Spot::Element(r)) = &ask.spot {
            let (f, refound) = element(&s, ask, r, false)?;
            found = f;
            if refound {
                notes.push(Note::Refound);
            }
        } else if ask.state != 0 {
            same_window(&s, ask)?;
        }
        if found.is_none()
            && matches!(ask.action, ScreenAction::Type | ScreenAction::Set)
            && ask.spot.is_none()
        {
            found = win(&s, &at.app.id).and_then(focused);
        }
        let events = match ask.action {
            ScreenAction::Drag => 22,
            ScreenAction::DoubleClick => 4,
            ScreenAction::Type => ask.text.chars().count().max(1),
            _ => 2,
        };
        let escape = ask.action == ScreenAction::Key && ask.text == "escape";
        if let Some(n) = s.interrupt_at.filter(|n| *n <= events && !escape) {
            let _ = n;
            s.interrupt_at = None;
            s.held_down.clear();
            return Err(refuse(
                INTERRUPTED,
                "The person stopped this. Ask before trying again.",
            ));
        }
        let raw = found.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
        let mut route = at.route;
        if route == Route::Background && s.ignores_background.iter().any(|p| matches(&raw, p)) {
            route = self.front_step(&mut s, at, 500, 2000)?;
        }
        if ask.action == ScreenAction::Focus {
            self.front_step(&mut s, at, 1000, 4000)?;
            s.front = at.app.id.clone();
        }
        let now = s.now;
        let sent = Sent {
            app: at.app.id.clone(),
            action: ask.action,
            route,
            spot: ask.spot.clone(),
            text: ask.text.clone(),
            at_ms: now,
        };
        s.sent.push(sent);
        let gone = apply(&mut s, at, found.as_ref(), &mut notes);
        let view = match gone {
            true => None,
            false => Some(read_now(&mut s, &ask.session, &at.app.id, Vec::new())),
        };
        Ok(ScreenActed { route, view, notes })
    }

    /// Step 2 of the ladder: wait for the person to be quiet, then act in
    /// front and give the front and the pointer back.
    fn front_step(
        &self,
        s: &mut Scene,
        at: &ScreenTarget,
        quiet: u64,
        most: u64,
    ) -> SenseResult<Route> {
        if at.ask.front == Front::Never {
            let m = format!(
                "{} must come to the front for this, and that is switched off.",
                at.app.name
            );
            return Err(refuse(NEEDS_FRONT, m));
        }
        let start = s.now;
        let busy = |t: u64| {
            let low = t as i64 - quiet as i64;
            let listed = (s.person_input.iter()).any(|i| *i as i64 > low && *i <= t);
            let every = s.person_every.is_some_and(|e| ((t / e) * e) as i64 > low);
            listed || every
        };
        let mut t = start;
        while busy(t) {
            t += 10;
            if t > start + most {
                s.now = start + most;
                let m = "You were using the computer, so nothing was sent. Try again in a moment.";
                return Err(refuse(BUSY_PERSON, m));
            }
        }
        s.now = t;
        s.front_step_at = Some(t);
        Ok(Route::Front)
    }
}

/// What the action does to the window; true when the app is gone.
fn apply(
    s: &mut Scene,
    at: &ScreenTarget,
    found: Option<&(usize, String)>,
    notes: &mut Vec<Note>,
) -> bool {
    let ask = &at.ask;
    let id = at.app.id.clone();
    let raw = found.map(|(_, l)| l.as_str()).unwrap_or(&ask.text);
    let effect = (s.effects.iter())
        .find(|(a, l, act, _)| {
            *a == id && *act == ask.action && (matches(raw, l) || *l == ask.text)
        })
        .map(|e| e.3.clone());
    match ask.action {
        ScreenAction::Open if win(s, &id).is_none() => {
            let installed = s.installed.iter().find(|a| a.id == id).cloned();
            let app = installed.unwrap_or_else(|| at.app.clone());
            match s.wins.iter_mut().find(|h| h.win.app.id == id) {
                Some(h) => h.running = true,
                None => {
                    let name = app.name.clone();
                    let w = super::script::Win::new(app, &name, &[]);
                    s.wins.push(Held {
                        win: w,
                        version: 0,
                        running: true,
                    });
                }
            }
            return false;
        }
        ScreenAction::Quit if effect.is_none() => {
            if let Some(h) = s.wins.iter_mut().find(|h| h.win.app.id == id) {
                h.running = false;
            }
            return true;
        }
        _ => {}
    }
    let mut text = ask.text.clone();
    if ask.action == ScreenAction::Type && text.contains(['\n', '\r']) {
        let words: Vec<&str> = text.split(['\n', '\r']).filter(|p| !p.is_empty()).collect();
        text = words.join(" ");
        notes.push(Note::LineBreaksLeftOut);
    }
    let writes = matches!(ask.action, ScreenAction::Type | ScreenAction::Set);
    let effect = effect.or(writes.then_some(Effect::SetValue));
    let kept = (s.keeps_value.iter())
        .find(|(l, _)| matches(raw, l))
        .map(|k| k.1.clone());
    let Some(h) = s.wins.iter_mut().find(|h| h.win.app.id == id && h.running) else {
        return true;
    };
    match effect.unwrap_or(Effect::Nothing) {
        Effect::Nothing => return false,
        Effect::Add(lines) => h.win.lines.extend(lines),
        Effect::Replace(lines) => h.win.lines = lines,
        Effect::SaveDialog(lines) => {
            h.win.lines = lines;
            notes.push(Note::SaveDialog);
        }
        Effect::SetValue => {
            let Some((i, _)) = found else { return false };
            let mut l = normal(&h.win.lines[*i]);
            let indent = "  ".repeat(l.depth);
            l.depth = 0;
            l.value = Some(kept.clone().unwrap_or(text));
            if let Some(k) = kept {
                notes.push(Note::FieldShows(k.chars().take(200).collect()));
            }
            h.win.lines[*i] = format!("{indent}{}", format_line(&l));
        }
        Effect::Closes => close_last(&mut h.win.lines),
        Effect::Prompt => {
            if let Some(p) = s.protected.first().cloned() {
                s.front = p;
            }
            return false;
        }
    }
    h.version += 1;
    false
}

/// Remove the last dialog or sheet and every line under it.
fn close_last(lines: &mut Vec<String>) {
    let start = lines.iter().rposition(|l| {
        let r = normal(l).role;
        r == "dialog" || r == "sheet"
    });
    let Some(start) = start else { return };
    let depth = normal(&lines[start]).depth;
    let end = (start + 1..lines.len())
        .find(|i| normal(&lines[*i]).depth <= depth)
        .unwrap_or(lines.len());
    lines.drain(start..end);
}
