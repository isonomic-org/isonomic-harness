// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_read {ago}`: the glance a running watch kept nearest to that
//! many minutes ago (rule LIV-13), one per call, with no ref anyone can
//! use.

use super::named;
use super::text::*;
use crate::screen::kit::Core;
use crate::screen::lines::{escape, find, format_line, parse_view, Caps, Line};
use crate::watch::{ago_suffix, Overlay};
use harness_core::kits::computer_errors::EXCLUDED_APP;
use harness_core::Value;
use harness_tools::{ToolCtx, ToolDone};

pub(super) async fn recall(
    core: &Core,
    cx: &ToolCtx,
    app: Option<&str>,
    needle: Option<&str>,
    ago: u8,
) -> Answer<ToolDone> {
    let app = app.map(str::trim).filter(|a| !a.is_empty());
    if let Some(a) = app {
        // An excluded app is refused as on a live read; one that no longer
        // runs may still have been kept.
        if let Err(e) = named(core, cx, a, true).await {
            if e.error.as_ref().is_some_and(|e| e.code == EXCLUDED_APP) {
                return Err(e);
            }
        }
    }
    // Only a watch its host started and still allows is read.
    if !core.may_recall(&cx.session).await {
        return no(fail(crate::watch::no_watch()));
    }
    let g = (core.desktop.recall(&cx.session, ago, app).await).map_err(fail)?;
    let (mut lines, _) = parse_view(&g.text);
    lines.iter_mut().for_each(|l| l.r#ref = None);
    let mut out = vec![format!(
        "{}: \"{}\" {}",
        escape(&g.app),
        cut_name(&g.window),
        ago_suffix(cx.now, g.at)
    )];
    let picked: Vec<&Line> = match needle {
        Some(f) => find(&lines, f).into_iter().map(|i| &lines[i]).collect(),
        None => lines.iter().collect(),
    };
    let cap = Caps::of(cx.result_cap).lines;
    out.extend(picked.iter().take(cap).map(|l| format_line(l)));
    let (body, hidden) = screen_text(&out.join("\n"));
    let (text, _) = fitted(core, cx, body).await;
    let at = crate::screen::AppRef {
        id: g.bundle.clone(),
        name: g.app.clone(),
    };
    let mut own = vec![("ago", Value::from(u64::from(ago)))];
    own.extend(safety_keys(hidden, &Overlay::NotTaken));
    let m = meta(core, "screen", Some((&at, &g.window)), true, own);
    Ok(with_meta(ToolDone::ok(text), m))
}
