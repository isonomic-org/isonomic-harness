// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reading tools: `screen_read`, `screen_apps`, `screen_wait`,
//! `screen_point` and `clipboard_read`. None of them sends input.

use super::text::*;
use super::{default_app, named, shown_names};
use crate::screen::diff::{diff, render};
use crate::screen::kit::Core;
use crate::screen::lines::{escape, format_line, is_ref, parse_view, Caps, Line};
use crate::screen::{AppWindows, Clip, Permit, WaitAsk, WindowPlace};
use harness_core::access::{Access, PreviewItem};
use harness_core::kits::computer_errors::{NO_APP, STALE_REF, TOO_LONG};
use harness_core::senses::errors::SENSES_NOT_PERMITTED;
use harness_core::Value;
use harness_tools::{ToolCtx, ToolDone};

/// The card of a reading tool, shown only where every call is asked.
pub(super) fn access(name: &str, input: &Value) -> Access {
    let field = |k: &str| text(input, k).ok().flatten().filter(|t| !t.is_empty());
    let app = field("app");
    let preview = match name {
        "screen_read" => {
            let mut items = vec![PreviewItem::new(
                "Read",
                app.as_deref().unwrap_or("The app in use"),
            )];
            items.extend(field("find").map(|f| PreviewItem::new("Find", &f)));
            items
        }
        "screen_apps" => {
            let what = app.map_or("Open apps and windows".into(), |a| {
                format!("Windows of {a}")
            });
            vec![PreviewItem::new("List", &what)]
        }
        "screen_wait" => {
            let secs = whole(input, "seconds").ok().flatten().unwrap_or(5);
            let what = match field("text") {
                Some(t) => format!(
                    "For \"{t}\" in {}, up to {secs} s",
                    app.as_deref().unwrap_or("the app in use")
                ),
                None => format!("{secs} s"),
            };
            vec![PreviewItem::new("Wait", &what)]
        }
        "clipboard_read" => vec![PreviewItem::new("Read", "The clipboard")],
        _ => Vec::new(),
    };
    screen_access(preview)
}

/// Either result as the call's result.
fn either(r: Answer<ToolDone>) -> ToolDone {
    r.unwrap_or_else(|e| *e)
}

pub(super) async fn screen_read(core: &Core, input: &Value, cx: &ToolCtx) -> ToolDone {
    either(read(core, input, cx).await)
}

async fn read(core: &Core, input: &Value, cx: &ToolCtx) -> Answer<ToolDone> {
    let app = text(input, "app")?;
    let needle = text(input, "find")?.filter(|f| !f.is_empty());
    if needle.as_ref().is_some_and(|f| f.chars().count() > 200) {
        return Err(bad("find is at most 200 characters.").into());
    }
    let changes = flag(input, "changes")?;
    if let Some(ago) = whole(input, "ago")? {
        if changes {
            return Err(bad("ago cannot be used with changes.").into());
        }
        if !(1..=10).contains(&ago) {
            return Err(bad("ago must be from 1 to 10 (minutes).").into());
        }
        return recall(core, cx, app.as_deref(), needle.as_deref(), ago as u32).await;
    }
    let id = match app {
        Some(a) => Some(named(core, cx, &a, false).await?.app.id),
        None => None,
    };
    let view = core
        .desktop
        .read(&cx.session, id.as_deref())
        .await
        .map_err(fail)?;
    let (lines, dropped) = parse_view(&view.text);
    let same = |s: &&crate::screen::state::Seen| s.view.window == view.window;
    let old = core.desks.with(&cx.session, |d| {
        let old = d
            .latest
            .get(&view.app.id)
            .filter(same)
            .map(|s| s.lines.clone());
        d.keep(view.clone(), lines.clone());
        old
    });
    let caps = Caps::of(cx.result_cap);
    let recording = core.desktop.status().screen_recording == Permit::Granted;
    let at = Some((&view.app, view.window.as_str()));
    let (body, shown) = match changes {
        true => {
            let d = diff(old.as_deref(), &lines);
            if d.is_empty() && !d.whole {
                let m = meta(
                    core,
                    "screen",
                    at,
                    false,
                    vec![("state", Value::from(view.state))],
                );
                return Ok(with_meta(ToolDone::ok("No change."), m));
            }
            match d.whole {
                false => (
                    render(&d, &escape(&view.app.name), &escape(&view.window)),
                    d.added.len() + d.changed.len(),
                ),
                true => {
                    let (b, shown) = view_body(&view, &lines, None, caps, recording);
                    let (head, rest) = b.split_once('\n').unwrap_or((&b, ""));
                    (
                        format!("{head}\n(whole window)\n{rest}")
                            .trim_end()
                            .to_owned(),
                        shown,
                    )
                }
            }
        }
        false => view_body(&view, &lines, needle.as_deref(), caps, recording),
    };
    let (out, cut) = fitted(core, cx, screen_text(&body)).await;
    let source = match view.source {
        crate::screen::ViewSource::Tree => "tree",
        crate::screen::ViewSource::Recognised => "recognised",
    };
    let own = vec![
        ("source", Value::from(source)),
        ("state", Value::from(view.state)),
        ("elements", n(lines.len())),
        ("shown", n(shown)),
        ("partial", Value::from(view.partial)),
        ("truncated", Value::from(cut)),
        ("dropped", n(dropped)),
    ];
    Ok(with_meta(
        ToolDone::ok(out),
        meta(core, "screen", at, true, own),
    ))
}

/// `ago`: the glance a watch kept, with no ref anyone can use.
async fn recall(
    core: &Core,
    cx: &ToolCtx,
    app: Option<&str>,
    needle: Option<&str>,
    ago: u32,
) -> Answer<ToolDone> {
    let g = core.desktop.recall(&cx.session, ago).await.map_err(fail)?;
    if let Some(a) = app {
        let a = a.trim();
        if !g.app.name.eq_ignore_ascii_case(a) && !g.app.id.eq_ignore_ascii_case(a) {
            let m = format!("Nothing is kept for {} from then.", cut_name(a));
            return Err(ToolDone::error(NO_APP, &m).into());
        }
    }
    let (mut lines, _) = parse_view(&g.text);
    lines.iter_mut().for_each(|l| l.r#ref = None);
    let mut out = vec![format!(
        "{}: \"{}\" (as it was {ago} minutes ago; refs cannot be used)",
        escape(&g.app.name),
        cut_name(&g.window)
    )];
    let picked: Vec<&Line> = match needle {
        Some(f) => crate::screen::lines::find(&lines, f)
            .into_iter()
            .map(|i| &lines[i])
            .collect(),
        None => lines.iter().collect(),
    };
    let cap = Caps::of(cx.result_cap).lines;
    out.extend(picked.iter().take(cap).map(|l| format_line(l)));
    let (text, _) = fitted(core, cx, screen_text(&out.join("\n"))).await;
    let m = meta(
        core,
        "screen",
        Some((&g.app, &g.window)),
        true,
        vec![("ago", Value::from(u64::from(ago)))],
    );
    Ok(with_meta(ToolDone::ok(text), m))
}

pub(super) async fn screen_apps(core: &Core, input: &Value, cx: &ToolCtx) -> ToolDone {
    either(apps(core, input, cx).await)
}

fn permission_line(core: &Core) -> String {
    let st = core.desktop.status();
    let w = |p: Permit| match p {
        Permit::Granted => "yes",
        Permit::Denied => "no",
        Permit::Unknown => "unknown",
    };
    let (a, r, e) = (
        w(st.accessibility),
        w(st.screen_recording),
        w(st.post_events),
    );
    format!("Permissions: accessibility {a}, screen recording {r}, input events {e}.")
}

/// One app's line of `screen_apps` (rule 22.1).
fn app_line(a: &AppWindows, shown: &str, most: usize) -> String {
    let name = escape(shown);
    if a.excluded {
        return format!("{name} (excluded; not read)");
    }
    if !a.running {
        return format!("{name} (not running)");
    }
    let front = if a.front { " (front)" } else { "" };
    let windows = a.windows.iter().take(most).map(|w| {
        let place = match w.place {
            WindowPlace::OnScreen => format!("{}x{}", w.size.0, w.size.1),
            WindowPlace::Minimized => "(minimized)".into(),
            WindowPlace::Hidden => "(hidden)".into(),
            WindowPlace::OtherSpace => "(other space)".into(),
            WindowPlace::FullScreen => "(full screen)".into(),
        };
        format!("\"{}\" {place}", cut_name(&w.title))
    });
    let mut line = format!("{name}{front}: {}", windows.collect::<Vec<_>>().join(", "));
    if a.windows.len() > most {
        line.push_str(&format!(", ({} more windows)", a.windows.len() - most));
    }
    line
}

async fn apps(core: &Core, input: &Value, cx: &ToolCtx) -> Answer<ToolDone> {
    let perms = permission_line(core);
    let one = match text(input, "app")?.filter(|a| !a.trim().is_empty()) {
        Some(a) => Some(named(core, cx, &a, true).await?),
        None => None,
    };
    let list = match &one {
        Some(a) => vec![a.clone()],
        None => match core.desktop.apps(&cx.session, None).await {
            Ok(l) => l,
            Err(e) if e.code == SENSES_NOT_PERMITTED => {
                let m = meta(core, "screen", None, false, vec![("apps", n(0))]);
                return Ok(with_meta(
                    ToolDone::ok(format!("(apps cannot be listed)\n{perms}")),
                    m,
                ));
            }
            Err(e) => return no(fail(e)),
        },
    };
    let ids: Vec<Value> = list
        .iter()
        .map(|a| Value::from(a.app.id.as_str()))
        .collect();
    let m = meta(
        core,
        "screen",
        None,
        true,
        vec![("apps", n(list.len())), ("ids", Value::Array(ids))],
    );
    if list.is_empty() {
        return Ok(with_meta(
            ToolDone::ok(format!("(no open windows)\n{perms}")),
            m,
        ));
    }
    let shown = shown_names(&list);
    let most = if one.is_some() { 30 } else { 8 };
    let mut lines: Vec<String> = (list.iter().zip(&shown))
        .take(20)
        .map(|(a, s)| app_line(a, s, most))
        .collect();
    if list.len() > 20 {
        lines.push(format!("({} more apps)", list.len() - 20));
    }
    let body = format!("{}\n{perms}", lines.join("\n"));
    let whole = screen_text(&body);
    let text = match whole.len() > cx.result_cap.unwrap_or(8_192) {
        false => whole,
        true => {
            fitted(
                core,
                cx,
                screen_text(&format!("{perms}\n{}", lines.join("\n"))),
            )
            .await
            .0
        }
    };
    Ok(with_meta(ToolDone::ok(text), m))
}

pub(super) async fn screen_wait(core: &Core, input: &Value, cx: &ToolCtx) -> ToolDone {
    either(wait(core, input, cx).await)
}

/// Seconds as a result writes them: one decimal when the wait ended early
/// below 10 s, else whole.
fn secs(ms: u64, early: bool) -> String {
    match early && ms < 10_000 {
        true => format!("{:.1} s", ms as f64 / 1000.0),
        false => format!("{} s", ms / 1000),
    }
}

async fn wait(core: &Core, input: &Value, cx: &ToolCtx) -> Answer<ToolDone> {
    let needle = text(input, "text")?.filter(|t| !t.is_empty());
    let gone = flag(input, "gone")?;
    let seconds = whole(input, "seconds")?.unwrap_or(5);
    if seconds > 30 {
        return Err(bad("Wait at most 30 seconds.").into());
    }
    if seconds < 1 {
        return Err(bad("Wait at least 1 second.").into());
    }
    if gone && needle.is_none() {
        return Err(bad("gone needs text.").into());
    }
    if needle.as_ref().is_some_and(|t| t.chars().count() > 200) {
        return Err(bad("text is at most 200 characters.").into());
    }
    let app = match text(input, "app")?.filter(|a| !a.trim().is_empty()) {
        Some(a) => named(core, cx, &a, false).await?.app,
        None => default_app(core, cx).await?,
    };
    let ask = WaitAsk {
        app: app.id.clone(),
        text: needle.clone().unwrap_or_default(),
        gone,
        ms: seconds as u64 * 1000,
    };
    let w = core
        .desktop
        .wait(&cx.session, &cx.call, &ask)
        .await
        .map_err(fail)?;
    let mut own = vec![
        ("met", Value::from(w.met)),
        ("after_ms", Value::from(w.after_ms)),
    ];
    let full = secs(w.after_ms, false);
    let text = match (&needle, w.met, gone) {
        (None, _, _) => format!("Waited {full}."),
        (Some(_), true, true) => format!("Gone after {}.", secs(w.after_ms, true)),
        (Some(_), false, true) => format!("Still there after {full}."),
        (Some(_), false, false) => format!("Not found after {full}."),
        (Some(t), true, false) => {
            let Some(view) = w.view else {
                return Ok(with_meta(
                    ToolDone::ok(format!("Found after {}.", secs(w.after_ms, true))),
                    meta(core, "screen", None, false, own),
                ));
            };
            let (lines, _) = parse_view(&view.text);
            let t = t.to_ascii_lowercase();
            let hits: Vec<String> = (lines.iter())
                .filter(|l| format_line(l).to_ascii_lowercase().contains(&t))
                .take(3)
                .map(|l| {
                    format_line(&Line {
                        depth: 0,
                        ..l.clone()
                    })
                })
                .collect();
            own.push(("state", Value::from(view.state)));
            core.desks
                .with(&cx.session, |d| d.keep(view.clone(), lines.clone()));
            let body = screen_text(&hits.join("\n"));
            let text = format!("Found after {}:\n{body}", secs(w.after_ms, true));
            let m = meta(core, "screen", Some((&view.app, &view.window)), true, own);
            return Ok(with_meta(ToolDone::ok(text), m));
        }
    };
    Ok(with_meta(
        ToolDone::ok(text),
        meta(core, "screen", Some((&app, "")), false, own),
    ))
}

pub(super) async fn screen_point(core: &Core, input: &Value, cx: &ToolCtx) -> ToolDone {
    either(point(core, input, cx).await)
}

/// An element as a card or a sentence names it: role and name.
pub(super) fn label_of(l: &Line) -> String {
    let bare = Line {
        depth: 0,
        value: None,
        states: Vec::new(),
        r#ref: None,
        ..l.clone()
    };
    format_line(&bare)
}

async fn point(core: &Core, input: &Value, cx: &ToolCtx) -> Answer<ToolDone> {
    let r = needed(input, "ref")?.trim().to_owned();
    if !is_ref(&r) {
        return Err(bad("ref looks like e7.").into());
    }
    let label = text(input, "label")?.filter(|l| !l.is_empty());
    if label.as_ref().is_some_and(|l| l.chars().count() > 80) {
        return no(ToolDone::error(
            TOO_LONG,
            "A label is at most 80 characters.",
        ));
    }
    let stale = || ToolDone::error(STALE_REF, "Read the window again: it changed.");
    let found = core.desks.with(&cx.session, |d| {
        let seen = d.holding(&r)?;
        let line = seen
            .lines
            .iter()
            .find(|l| l.r#ref.as_deref() == Some(r.as_str()))?;
        Some((
            seen.view.state,
            label_of(line),
            seen.view.app.clone(),
            seen.view.window.clone(),
        ))
    });
    let (state, element, app, window) = found.ok_or_else(stale)?;
    let shown = label.unwrap_or_else(|| element.clone());
    let p = core
        .desktop
        .point(&cx.session, state, &r, &shown)
        .await
        .map_err(fail)?;
    let text = match p.shown {
        true => format!("Pointed at {element}."),
        false => format!("{element} is not visible now."),
    };
    let own = vec![
        ("state", Value::from(state)),
        ("ref", Value::from(r.as_str())),
        ("shown", Value::from(p.shown)),
    ];
    Ok(with_meta(
        ToolDone::ok(text),
        meta(core, "screen", Some((&app, &window)), false, own),
    ))
}

pub(super) async fn clipboard_read(core: &Core, cx: &ToolCtx) -> ToolDone {
    let clip = match core.desktop.clip_read(&cx.session).await {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    match clip {
        Clip::Text(t) => {
            let count = t.chars().count();
            let body = format!("Clipboard (text, {count} characters):\n{t}");
            let (text, _) = fitted(core, cx, screen_text(&body)).await;
            with_meta(
                ToolDone::ok(text),
                meta(core, "screen", None, true, vec![("characters", n(count))]),
            )
        }
        Clip::Other(kinds) => {
            let text = match kinds.is_empty() {
                true => "The clipboard holds no text. It is empty.".to_owned(),
                false => format!(
                    "The clipboard holds no text. It holds {}.",
                    kinds.join(" and ")
                ),
            };
            with_meta(
                ToolDone::ok(text),
                meta(core, "screen", None, false, vec![("characters", n(0))]),
            )
        }
    }
}
