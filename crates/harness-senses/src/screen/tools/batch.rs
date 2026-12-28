// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_steps`: up to 8 actions in one app under one approval. Every
//! step is resolved before the person is asked; the steps are fixed then,
//! and text that appears during the batch cannot add or change one.

use super::act::{ask_of, point_of, room, taken};
use super::card::{point_words, warning_items};
use super::named;
use super::said::{notes, sentence, view_part};
use super::text::*;
use crate::screen::kit::Core;
use crate::screen::lines::{escape, is_ref};
use crate::screen::steps::{parse_steps, step_error, Step};
use crate::screen::{AppRef, ScreenAction, ScreenTarget, Spot};
use harness_core::access::{Access, PreviewItem};
use harness_core::kits::computer_errors::{INTERRUPTED, MIXED_APPS, NO_APP, STALE_REF};
use harness_core::Value;
use harness_tools::{ToolCtx, ToolDone};
use ScreenAction::*;

/// A step's ref must be in the batch's app's latest view (rule 30.3).
fn in_app(core: &Core, cx: &ToolCtx, n: usize, step: &Step, app: &AppRef) -> Answer<()> {
    let refs = [&step.target, &step.to]
        .into_iter()
        .flatten()
        .filter(|r| is_ref(r));
    for r in refs {
        let (here, elsewhere) = core.desks.with(&cx.session, |d| {
            let has = |id: &str| {
                d.latest.get(id).is_some_and(|s| {
                    s.lines
                        .iter()
                        .any(|l| l.r#ref.as_deref() == Some(r.as_str()))
                })
            };
            let other = d
                .latest
                .values()
                .find(|s| s.view.app.id != app.id && has(&s.view.app.id));
            (has(&app.id), other.map(|s| s.view.app.name.clone()))
        });
        match (here, elsewhere) {
            (true, _) => {}
            (false, Some(other)) => {
                let m = format!(
                    "Step {n} is in {}. A batch stays in one app.",
                    escape(&other)
                );
                return Err(ToolDone::error(MIXED_APPS, &m).into());
            }
            (false, None) => {
                return no(ToolDone::error(
                    STALE_REF,
                    &format!("Step {n}: Read the window again: it changed."),
                ));
            }
        }
    }
    Ok(())
}

/// The words of one step on the card.
fn step_words(t: &ScreenTarget, point: Option<(u32, (u32, u32))>) -> String {
    let spot = match &t.ask.spot {
        Some(Spot::Point { .. }) => point_words(point.map(|p| p.0), point.map(|p| p.1)),
        _ => t.label.split(" to ").next().unwrap_or("").to_owned(),
    };
    let text = &t.ask.text;
    let holding = |w: &str| match text.is_empty() {
        true => format!("{w} {spot}"),
        false => format!("{w} {spot} holding {text}"),
    };
    match t.ask.action {
        Click => holding("Click"),
        DoubleClick => holding("Double click"),
        RightClick => holding("Right click"),
        MiddleClick => holding("Middle click"),
        Type if t.ask.spot.is_some() => format!("Type \"{text}\" into {spot}"),
        Type => format!("Type \"{text}\""),
        Set => format!("Set {spot} to \"{text}\""),
        Key => format!("Press {text}"),
        Select => format!("Select \"{text}\" in {spot}"),
        Scroll if text.is_empty() => format!("Scroll {spot} into view"),
        Scroll if t.ask.spot.is_some() => format!("Scroll {text} in {spot}"),
        Scroll => format!("Scroll {text}"),
        Drag => {
            let end = t
                .label
                .split_once(" to ")
                .map_or("a point".to_owned(), |(_, e)| e.to_owned());
            format!("Drag {spot} to {end}")
        }
        Menu => format!("Choose {text}"),
        _ => "Act".into(),
    }
}

pub(super) async fn access(core: &Core, input: &Value, cx: &ToolCtx) -> Answer<Access> {
    let latched = core.desks.with(&cx.session, |d| d.latched);
    if latched {
        return Err(super::act::stopped().into());
    }
    let steps = parse_steps(&needed(input, "steps")?).map_err(fail)?;
    room(core, &cx.session, steps.len() as u32)?;
    let app = match text(input, "app")?.filter(|a| !a.trim().is_empty()) {
        Some(a) => named(core, cx, &a, false).await?.app,
        None => core
            .desks
            .with(&cx.session, |d| d.last_app.clone())
            .ok_or_else(|| ToolDone::error(NO_APP, "Read a window first."))?,
    };
    let count = steps.len();
    let mut targets = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let n = i + 1;
        in_app(core, cx, n, step, &app)?;
        let prefix = |e: Refused| Box::new(prefixed(n, *e));
        let mut ask = ask_of(core, cx, step, Some(&app)).await.map_err(prefix)?;
        ask.batch = Some((n as u8, count as u8));
        let t = core
            .desktop
            .target(&ask)
            .await
            .map_err(|e| fail(step_error(n, e)))?;
        targets.push(t);
    }
    let last = core.desks.with(&cx.session, |d| d.last_acted.clone());
    let window = targets.first().map_or(String::new(), |t| t.window.clone());
    let lines: Vec<String> = (targets.iter().enumerate())
        .map(|(i, t)| format!("{}. {}", i + 1, step_words(t, point_of(core, t))))
        .collect();
    let mut items = vec![
        PreviewItem::new("App", &format!("{} ({})", escape(&app.name), app.id)),
        PreviewItem::new("Window", &escape(&window)),
        PreviewItem::new("Steps", &lines.join("\n")),
    ];
    let mut said: Vec<String> = Vec::new();
    for w in targets.iter().flat_map(|t| warning_items(t, last.as_ref())) {
        if !said.contains(&w) {
            items.push(PreviewItem::warning(&w));
            said.push(w);
        }
    }
    core.desks
        .with(&cx.session, |d| d.kept.insert(cx.call.clone(), targets));
    Ok(app_access(&app.id, &app.name, items))
}

/// A step's refusal with its number before the message.
fn prefixed(n: usize, mut e: ToolDone) -> ToolDone {
    if let Some(err) = e.error.as_mut() {
        if !err.message.starts_with("Step ") {
            err.message = format!("Step {n}: {}", err.message);
            e.content = vec![harness_core::Block::text(err.message.clone())];
        }
    }
    e
}

pub(super) async fn screen_steps(core: &Core, cx: &ToolCtx) -> ToolDone {
    let targets = match taken(core, cx) {
        Ok(t) if !t.is_empty() => t,
        Ok(_) => return super::unresolved(),
        Err(e) => return *e,
    };
    if let Err(e) = room(core, &cx.session, targets.len() as u32) {
        return *e;
    }
    let app = targets[0].app.clone();
    let before = core.desks.with(&cx.session, |d| {
        d.latest.get(&app.id).map(|s| s.view.clone())
    });
    let (mut lines, mut routes, mut last_view, mut failed) = (Vec::new(), Vec::new(), None, None);
    for (i, t) in targets.iter().enumerate() {
        let n = i + 1;
        core.desks.with(&cx.session, |d| d.actions += 1);
        match core.desktop.act(t).await {
            Ok(acted) => {
                let said = sentence(t, &acted, point_of(core, t));
                let mut first = said.unwrap_or_default();
                let notes = notes(t, &acted.notes);
                if first.is_empty() {
                    first = notes.first().cloned().unwrap_or_default();
                }
                lines.push(format!("{n} ok: {first}"));
                lines.extend(
                    notes
                        .iter()
                        .filter(|l| **l != first)
                        .map(|l| format!("  {l}")),
                );
                routes.push(Value::from(acted.route.words()));
                last_view = acted.view.or(last_view);
            }
            Err(e) => {
                if e.code == INTERRUPTED {
                    core.desks.with(&cx.session, |d| d.latched = true);
                }
                lines.push(format!("{n} failed: {} {}", e.code, e.message));
                lines.push(format!("Stopped at step {n} of {}.", targets.len()));
                failed = Some((n, e.code));
                break;
            }
        }
    }
    // Every step handed to the backend counts, the failed one too (rule
    // 30.6), as the live count did.
    let succeeded = routes.len();
    let ran = succeeded + usize::from(failed.is_some());
    if succeeded > 0 {
        core.desks
            .with(&cx.session, |d| d.last_acted = Some(app.clone()));
    }
    let view = view_part(core, cx, before.as_ref(), last_view.as_ref()).await;
    let untrusted = view.starts_with(FIRST);
    if !view.is_empty() {
        lines.push(view);
    }
    let mut own = vec![
        ("steps", n(targets.len())),
        ("ran", n(ran)),
        ("routes", Value::Array(routes)),
    ];
    // The failed step's code, so a resumed session finds the latch of a
    // batch that stopped after some steps ran (rule 28.6).
    if let Some((k, code)) = &failed {
        own.push(("failed_step", n(*k)));
        own.push(("failed_code", Value::from(*code)));
    }
    let m = meta(
        core,
        "app",
        Some((&app, &targets[0].window)),
        untrusted,
        own,
    );
    let text = lines.join("\n");
    let done = match failed {
        Some((_, code)) if succeeded == 0 => ToolDone::error(code, &text),
        _ => ToolDone::ok(text),
    };
    with_meta(done, m)
}
