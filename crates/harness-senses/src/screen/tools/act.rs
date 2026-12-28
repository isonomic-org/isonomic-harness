// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_act` and `clipboard_write`. `access` resolves the action with
//! the backend, which changes nothing, and keeps the target; the card is
//! built from it; `call` runs only what was kept, only after an allow.

use super::card::{preview, warning_items};
use super::said::{notes, sentence, view_part};
use super::text::*;
use super::{named, unresolved};
use crate::screen::geometry::{parse_point, to_picture, to_window};
use crate::screen::kit::Core;
use crate::screen::lines::is_ref;
use crate::screen::steps::{check, on_app, parse_action, Step};
use crate::screen::{AppRef, ScreenAction, ScreenAsk, ScreenTarget, ScreenView, Spot};
use harness_core::access::{Access, PreviewItem};
use harness_core::kits::computer_errors::*;
use harness_core::{SessionId, Value};
use harness_tools::{ToolCtx, ToolDone};

/// The answer while the turn is latched (rule 28.4).
pub(super) fn stopped() -> ToolDone {
    ToolDone::error(
        INTERRUPTED,
        "The person stopped this. Ask before trying again.",
    )
}

/// The refusal of a call that ran without the person's allow.
pub(super) fn not_allowed() -> ToolDone {
    ToolDone::denied("This action needs the person's allow.")
}

/// Refuse when the turn is latched or has no room for `more` actions.
pub(super) fn room(core: &Core, s: &SessionId, more: u32) -> Answer<()> {
    let (latched, ran) = core.desks.with(s, |d| (d.latched, d.actions));
    let max = core.settings.max_actions;
    match () {
        _ if latched => no(stopped()),
        _ if ran >= max => {
            let m = format!("This turn already ran {max} actions. Ask the person how to go on.");
            no(ToolDone::error(TOO_MANY, &m))
        }
        _ if ran + more > max => {
            let m = format!(
                "This turn has room for {} more actions, not {more}.",
                max - ran
            );
            no(ToolDone::error(TOO_MANY, &m))
        }
        _ => Ok(()),
    }
}

fn stale() -> ToolDone {
    ToolDone::error(STALE_REF, "Read the window again: it changed.")
}

/// The latest view of an app.
fn latest(core: &Core, s: &SessionId, app: &str) -> Option<ScreenView> {
    core.desks
        .with(s, |d| d.latest.get(app).map(|seen| seen.view.clone()))
}

/// A spot as written, in the app's latest view: a ref of that view, or a
/// point in its current picture. With `app` unknown, a ref finds its view.
fn spot(
    core: &Core,
    s: &SessionId,
    written: &str,
    app: Option<&AppRef>,
) -> Answer<(Spot, ScreenView)> {
    if is_ref(written) {
        let view = core.desks.with(s, |d| match app {
            Some(a) => d
                .latest
                .get(&a.id)
                .filter(|seen| {
                    seen.lines
                        .iter()
                        .any(|l| l.r#ref.as_deref() == Some(written))
                })
                .map(|seen| seen.view.clone()),
            None => d.holding(written).map(|seen| seen.view.clone()),
        });
        return view
            .map(|v| (Spot::Element(written.into()), v))
            .ok_or_else(|| Box::new(stale()));
    }
    let at = parse_point(written).ok_or_else(|| bad("A point is two whole numbers: x,y."))?;
    let app = app
        .cloned()
        .or_else(|| core.desks.with(s, |d| d.last_app.clone()));
    let app = app.ok_or_else(|| ToolDone::error(NO_PICTURE, "Look at the window first."))?;
    // A point is mapped into the window's current state: one that was
    // only looked at has none yet.
    let view = latest(core, s, &app.id)
        .ok_or_else(|| ToolDone::error(NO_PICTURE, "Read the window first, then look at it."))?;
    let shot = core.desks.with(s, |d| {
        d.current(&app.id, &view.window)
            .map(|sh| sh.picture.clone())
    });
    let pic = shot.ok_or_else(|| ToolDone::error(NO_PICTURE, "Look at the window first."))?;
    if pic.window_size != view.size {
        return no(ToolDone::error(
            NO_PICTURE,
            "Look again: the window changed size.",
        ));
    }
    let (x, y) = to_window(at, (pic.width, pic.height), view.size).map_err(fail)?;
    Ok((Spot::Point { x, y }, view))
}

/// The picture number and pixel of a point target, for the card and meta.
pub(super) fn point_of(core: &Core, t: &ScreenTarget) -> Option<(u32, (u32, u32))> {
    let Some(Spot::Point { x, y }) = t.ask.spot else {
        return None;
    };
    core.desks.with(&t.ask.session, |d| {
        let shot = d.current(&t.app.id, &t.window)?;
        let p = &shot.picture;
        Some((
            shot.n,
            to_picture((x, y), (p.width, p.height), p.window_size),
        ))
    })
}

/// One action's ask: its spot resolved in the session's views (rule 5.2),
/// its text in canonical form. `app` fixes the app (a batch).
pub(super) async fn ask_of(
    core: &Core,
    cx: &ToolCtx,
    step: &Step,
    app: Option<&AppRef>,
) -> Answer<ScreenAsk> {
    let text = check(step).map_err(fail)?;
    let s = &cx.session;
    let mut ask = ScreenAsk {
        session: s.clone(),
        call: cx.call.clone(),
        state: 0,
        app: None,
        action: step.action,
        spot: None,
        text,
        to: None,
        front: core.settings.front,
        batch: None,
    };
    if on_app(step.action) {
        let named_app = match step.action {
            ScreenAction::Resize => core
                .desks
                .with(s, |d| d.last_app.clone())
                .ok_or_else(read_first)?,
            ScreenAction::Focus => {
                named(core, cx, step.text.split(": ").next().unwrap_or(""), false)
                    .await?
                    .app
            }
            a => {
                let found = named(core, cx, &step.text, a == ScreenAction::Open).await?;
                match (a, found.running) {
                    (ScreenAction::Open, true) => {
                        let m = format!("{} is already open.", found.app.name);
                        return Err(ToolDone::ok(m).into());
                    }
                    (ScreenAction::Quit, false) => {
                        return no(ToolDone::error(
                            NO_APP,
                            &format!("{} is not running.", found.app.name),
                        ));
                    }
                    _ => found.app,
                }
            }
        };
        ask.app = Some(named_app);
        return Ok(ask);
    }
    let view = match &step.target {
        Some(w) => {
            let (sp, view) = spot(core, s, w, app)?;
            ask.spot = Some(sp);
            view
        }
        None => {
            let last = app
                .cloned()
                .or_else(|| core.desks.with(s, |d| d.last_app.clone()));
            let last = last.ok_or_else(read_first)?;
            latest(core, s, &last.id).ok_or_else(read_first)?
        }
    };
    if let Some(end) = &step.to {
        let end_app = (!is_ref(end)).then_some(&view.app);
        let (sp, end_view) = spot(core, s, end, end_app)?;
        if end_view.app.id != view.app.id || end_view.window != view.window {
            return no(ToolDone::error(
                OUT_OF_BOUNDS,
                "Both ends of a drag must be in the same window.",
            ));
        }
        ask.to = Some(sp);
    }
    ask.state = view.state;
    Ok(ask)
}

fn read_first() -> ToolDone {
    ToolDone::error(NO_APP, "Read a window first.")
}

pub(super) async fn access(core: &Core, input: &Value, cx: &ToolCtx) -> Answer<Access> {
    room(core, &cx.session, 1)?;
    let action = parse_action(needed(input, "action")?.trim()).map_err(fail)?;
    let step = Step {
        action,
        target: text(input, "ref")?
            .map(|r| r.trim().to_owned())
            .filter(|r| !r.is_empty()),
        text: text(input, "text")?.unwrap_or_default(),
        to: text(input, "to")?
            .map(|r| r.trim().to_owned())
            .filter(|r| !r.is_empty()),
    };
    let ask = ask_of(core, cx, &step, None).await?;
    let t = core.desktop.target(&ask).await.map_err(fail)?;
    let last = core.desks.with(&cx.session, |d| d.last_acted.clone());
    let point = point_of(core, &t);
    let mut items = preview(&t, point.map(|p| p.0), point.map(|p| p.1));
    items.extend(
        warning_items(&t, last.as_ref())
            .iter()
            .map(|w| PreviewItem::warning(w)),
    );
    let (id, name) = (t.app.id.clone(), t.app.name.clone());
    core.desks
        .with(&cx.session, |d| d.kept.insert(cx.call.clone(), vec![t]));
    Ok(app_access(&id, &name, items))
}

/// The kept targets of a call that a person allowed.
pub(super) fn taken(core: &Core, cx: &ToolCtx) -> Answer<Vec<ScreenTarget>> {
    let kept = core.desks.with(&cx.session, |d| d.kept.remove(&cx.call));
    match (kept, cx.approved) {
        (None, _) => no(unresolved()),
        (Some(_), false) => no(not_allowed()),
        (Some(t), true) => Ok(t),
    }
}

pub(super) async fn screen_act(core: &Core, cx: &ToolCtx) -> ToolDone {
    let t = match taken(core, cx)
        .and_then(|t| t.into_iter().next().ok_or_else(|| Box::new(unresolved())))
    {
        Ok(t) => t,
        Err(e) => return *e,
    };
    if let Err(e) = room(core, &cx.session, 1) {
        return *e;
    }
    let before = latest(core, &cx.session, &t.app.id);
    let point = point_of(core, &t);
    core.desks.with(&cx.session, |d| d.actions += 1);
    let mut own = vec![
        (
            "action",
            Value::from(crate::screen::steps::word(t.ask.action)),
        ),
        ("ran", n(1)),
    ];
    if let Some((p, (x, y))) = point {
        own.push(("picture", Value::from(format!("p{p}"))));
        own.push(("at", Value::from(format!("{x},{y}"))));
    }
    let acted = match core.desktop.act(&t).await {
        Ok(a) => a,
        Err(e) => {
            if e.code == INTERRUPTED {
                core.desks.with(&cx.session, |d| d.latched = true);
            }
            return with_meta(
                fail(e),
                meta(core, "app", Some((&t.app, &t.window)), false, own),
            );
        }
    };
    core.desks
        .with(&cx.session, |d| d.last_acted = Some(t.app.clone()));
    let mut lines = Vec::new();
    if t.person_used {
        lines.push("(the person used this window)".to_owned());
    }
    lines.extend(sentence(&t, &acted, point));
    lines.extend(notes(&t, &acted.notes));
    let view = view_part(core, cx, before.as_ref(), acted.view.as_ref()).await;
    let untrusted = view.starts_with(FIRST);
    if !view.is_empty() {
        lines.push(view);
    }
    own.push(("route", Value::from(acted.route.words())));
    own.push((
        "refound",
        Value::from(acted.notes.contains(&crate::screen::Note::Refound)),
    ));
    if let Some(v) = &acted.view {
        own.push(("state", Value::from(v.state)));
    }
    let m = meta(core, "app", Some((&t.app, &t.window)), untrusted, own);
    with_meta(ToolDone::ok(lines.join("\n")), m)
}

const CLIP_MAX: usize = 20_000;

pub(super) async fn clip_access(core: &Core, input: &Value, cx: &ToolCtx) -> Answer<Access> {
    let latched = core.desks.with(&cx.session, |d| d.latched);
    if latched {
        return Err(stopped().into());
    }
    let text = needed(input, "text")?;
    if text.is_empty() {
        return Err(bad("text is empty.").into());
    }
    if text.chars().count() > CLIP_MAX {
        return no(ToolDone::error(
            TOO_LONG,
            "The clipboard takes at most 20000 characters.",
        ));
    }
    let items = vec![
        PreviewItem::new("Action", "Replace the clipboard"),
        PreviewItem::new("Text", &text),
    ];
    core.desks
        .with(&cx.session, |d| d.kept.insert(cx.call.clone(), Vec::new()));
    Ok(app_access("clipboard", "Clipboard", items))
}

pub(super) async fn clipboard_write(core: &Core, input: &Value, cx: &ToolCtx) -> ToolDone {
    if let Err(e) = taken(core, cx) {
        return *e;
    }
    let text = match needed(input, "text") {
        Ok(t) => t,
        Err(e) => return *e,
    };
    if let Err(e) = core.desktop.clip_write(&cx.session, &text).await {
        return fail(e);
    }
    let count = text.chars().count();
    let own = vec![("characters", n(count)), ("restorable", Value::from(true))];
    let m = meta(core, "app", None, false, own);
    with_meta(
        ToolDone::ok(format!("Copied {count} characters to the clipboard.")),
        m,
    )
}
