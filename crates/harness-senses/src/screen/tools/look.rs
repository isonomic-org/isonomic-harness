// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_look`: a still picture of a window, a region of it, or the
//! main display. The harness never holds the bytes: the backend stores
//! the picture as a blob, and the result carries it as an attachment
//! whose text is the recognised text, escaped and marked as read from
//! the screen, so the request can be rebuilt from the log alone.

use super::text::*;
use super::{default_app, named};
use crate::screen::geometry::{from_region, padded, parse_region};
use crate::screen::kit::Core;
use crate::screen::lines::{escape, Caps};
use crate::screen::state::Shot;
use crate::screen::{AppRef, Picture, PictureAsk, Region};
use harness_core::access::{Access, PreviewItem};
use harness_core::kits::computer_errors::NO_PICTURE;
use harness_core::{Attachment, Block, Value};
use harness_tools::{ToolCtx, ToolDone};

/// The card, shown only where every call is asked.
pub(super) fn access(input: &Value) -> Access {
    let field = |k: &str| {
        text(input, k)
            .ok()
            .flatten()
            .filter(|t| !t.trim().is_empty())
    };
    let what = match field("app") {
        Some(a) if a.trim().eq_ignore_ascii_case("screen") => "The main display".to_owned(),
        Some(a) => a,
        None => "The app in use".into(),
    };
    let mut items = vec![PreviewItem::new("Look", &what)];
    items.extend(field("region").map(|r| PreviewItem::new("Region", &r)));
    screen_access(items)
}

pub(super) async fn screen_look(core: &Core, input: &Value, cx: &ToolCtx) -> ToolDone {
    look(core, input, cx).await.unwrap_or_else(|e| *e)
}

fn no_picture() -> ToolDone {
    ToolDone::error(NO_PICTURE, "Look at the window first.")
}

/// The region asked for, in the current full picture of the app's window.
fn region_of(core: &Core, cx: &ToolCtx, app: &AppRef, written: &str) -> Answer<(Shot, Region)> {
    let s = &cx.session;
    let (shot, size) = core.desks.with(s, |d| {
        let window = d
            .latest
            .get(&app.id)
            .map(|seen| (seen.view.window.clone(), seen.view.size));
        let full = d
            .shots
            .iter()
            .rev()
            .filter(|sh| sh.region_of.is_none() && sh.picture.app.id == app.id);
        let mut full =
            full.filter(|sh| window.as_ref().is_none_or(|(w, _)| sh.picture.window == *w));
        (full.next().cloned(), window.map(|w| w.1))
    });
    let shot = shot.ok_or_else(no_picture)?;
    if size.is_some_and(|sz| sz != shot.picture.window_size) {
        return no(ToolDone::error(
            NO_PICTURE,
            "Look again: the window changed size.",
        ));
    }
    let p = &shot.picture;
    let r = parse_region(written, (p.width, p.height)).map_err(fail)?;
    Ok((shot, r))
}

async fn look(core: &Core, input: &Value, cx: &ToolCtx) -> Answer<ToolDone> {
    let app_text = text(input, "app")?.filter(|a| !a.trim().is_empty());
    let region_text = text(input, "region")?.filter(|r| !r.trim().is_empty());
    let display = app_text
        .as_ref()
        .is_some_and(|a| a.trim().eq_ignore_ascii_case("screen"));
    let edge = Caps::of(cx.result_cap).long_edge;
    let (ask, from) = match (&region_text, display) {
        (Some(_), true) => return no(bad("A region needs a window, not the whole display.")),
        (None, true) => (PictureAsk::window(Some("screen".into()), edge), None),
        (None, false) => {
            let id = match &app_text {
                Some(a) => Some(named(core, cx, a, false).await?.app.id),
                None => None,
            };
            (PictureAsk::window(id, edge), None)
        }
        (Some(r), false) => {
            let app = match &app_text {
                Some(a) => named(core, cx, a, false).await?.app,
                None => default_app(core, cx).await?,
            };
            let (shot, region) = region_of(core, cx, &app, r)?;
            let size = (shot.picture.width, shot.picture.height);
            let grown = padded(region, size);
            (
                PictureAsk::region(app.id, grown, size, edge),
                Some((shot.n, grown)),
            )
        }
    };
    let pic = core
        .desktop
        .picture(&cx.session, &ask)
        .await
        .map_err(fail)?;
    let written = region_text.as_deref().map(str::trim);
    let same = core.desks.with(&cx.session, |d| {
        let newest = d.shots.iter().rev().find(|sh| {
            sh.picture.app.id == pic.app.id
                && sh.picture.window == pic.window
                && sh.region.as_deref() == written
        });
        let same = newest
            .filter(|sh| sh.picture.hash == pic.hash && d.same_streak < 2)
            .map(|sh| sh.n);
        match same {
            Some(_) => d.same_streak += 1,
            None => d.same_streak = 0,
        }
        same
    });
    if let Some(k) = same {
        core.desktop
            .discard(&cx.session, std::slice::from_ref(&pic.blob))
            .await;
        let own = vec![("same_as", Value::from(format!("p{k}")))];
        let m = meta(core, "screen", Some((&pic.app, &pic.window)), false, own);
        return Ok(with_meta(ToolDone::ok(format!("Same as picture p{k}.")), m));
    }
    let (n, dropped) = core.desks.with(&cx.session, |d| {
        let n = d.next_shot;
        d.next_shot += 1;
        let shot = Shot {
            n,
            picture: pic.clone(),
            region_of: from.map(|f| f.0),
            region: written.map(str::to_owned),
        };
        d.shots.push_back(shot);
        let mut dropped = Vec::new();
        while d.shots.len() > core.settings.max_pictures {
            dropped.extend(d.shots.pop_front().map(|sh| sh.picture.blob));
        }
        (n, dropped)
    });
    if !dropped.is_empty() {
        core.desktop.discard(&cx.session, &dropped).await;
    }
    Ok(answer(core, cx, &pic, n, from, written).await)
}

/// The recognised lines, `text "…" @x,y` in the pixels of the full picture.
fn recognised(pic: &Picture, from: Option<(u32, Region)>) -> Option<Vec<String>> {
    let lines = pic.lines.as_ref()?;
    let at = |x: u32, y: u32| match from {
        Some((_, r)) => from_region((x, y), r, (pic.width, pic.height)),
        None => (x, y),
    };
    let line = |b: &crate::screen::Recognised| {
        let (x, y) = at(b.x, b.y);
        format!("text \"{}\" @{x},{y}", escape(&b.text))
    };
    Some(lines.iter().map(line).collect())
}

async fn answer(
    core: &Core,
    cx: &ToolCtx,
    pic: &Picture,
    n: u32,
    from: Option<(u32, Region)>,
    written: Option<&str>,
) -> ToolDone {
    let size = format!("{}x{} px", pic.width, pic.height);
    let blob = pic.blob.as_str();
    let what = match pic.app.id.as_str() {
        "screen" => "the main display".to_owned(),
        _ => format!("{} \"{}\"", escape(&pic.app.name), cut_name(&pic.window)),
    };
    let head = match (from, written) {
        (Some((k, _)), Some(r)) => format!(
            "Picture p{n} (region {r} of p{k}; coordinates stay those of p{k}): {what}, {size}, attachment {blob}."
        ),
        _ => format!("Picture p{n}: {what}, {size}, scale {:.2}, attachment {blob}.", pic.scale),
    };
    let mut body = vec![head];
    if !pic.left_out.is_empty() {
        let left: Vec<String> = pic.left_out.iter().map(|l| escape(l)).collect();
        body.push(format!("Left out: {}.", left.join(", ")));
    }
    let lines = recognised(pic, from);
    match &lines {
        None => body.push("(the text of this picture could not be read)".into()),
        Some(l) if l.is_empty() => body.push("(no text found in the picture)".into()),
        Some(l) => body.extend(l.iter().cloned()),
    }
    let (mut whole, mut hidden) = screen_text(&body.join("\n"));
    if whole.len() > cx.result_cap.unwrap_or(8_192) {
        body.insert(1, "(more text: use region)".into());
        (whole, hidden) = screen_text(&body.join("\n"));
    }
    let (text, _) = fitted(core, cx, whole).await;
    let attachment = Attachment {
        blob: pic.blob.clone(),
        name: format!("screen-p{n}.jpg"),
        media_type: "image/jpeg".into(),
        bytes: pic.bytes,
        text: Some(attached_text(pic)),
        width: Some(pic.width),
        height: Some(pic.height),
    };
    let mut own = vec![
        ("picture", Value::from(format!("p{n}"))),
        ("blob", Value::from(blob)),
        ("width", Value::from(u64::from(pic.width))),
        ("height", Value::from(u64::from(pic.height))),
        ("scale", Value::from(pic.scale)),
        ("lines", n_of(lines.as_ref())),
    ];
    own.extend(from.map(|(k, _)| ("region_of", Value::from(format!("p{k}")))));
    own.extend(safety_keys(hidden, &pic.overlay));
    let mut done = ToolDone::ok(text);
    done.content.push(Block::Attachment(attachment));
    with_meta(
        done,
        meta(core, "screen", Some((&pic.app, &pic.window)), true, own),
    )
}

/// The attachment's text: the recognised boxes, escaped (rule 27.2), after
/// the first line of rule 27.1; empty when nothing was recognised.
fn attached_text(pic: &Picture) -> String {
    let boxes: Vec<String> = pic
        .lines
        .iter()
        .flatten()
        .map(|b| escape(&b.text))
        .collect();
    match boxes.is_empty() {
        true => String::new(),
        false => screen_text(&boxes.join("\n")).0,
    }
}

fn n_of(lines: Option<&Vec<String>>) -> Value {
    n(lines.map_or(0, Vec::len))
}
