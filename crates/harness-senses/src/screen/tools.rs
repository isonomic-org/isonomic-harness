// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`ScreenTool`]: one tool of the computer kit. `access` parses the
//! input, resolves what the call touches and keeps it; the loop judges;
//! `call` runs what was kept. A failure in `access` is the call's result,
//! and nothing is asked.

mod act;
mod batch;
pub mod card;
mod look;
mod read;
mod recall;
mod said;
pub(crate) mod text;

use super::kit::Core;
use super::{AppRef, AppWindows};
use harness_core::access::Access;
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::{EXCLUDED_APP, NO_APP};
use harness_core::kits::{KitSpec, COMPUTER_SPECS};
use harness_core::offer::KitMember;
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;
use text::{fail, no, Answer};

/// One tool of the computer kit.
pub struct ScreenTool {
    name: &'static str,
    core: Arc<Core>,
}

impl ScreenTool {
    pub(crate) fn new(name: &'static str, core: Arc<Core>) -> Self {
        ScreenTool { name, core }
    }

    fn def(&self) -> &'static KitSpec {
        let found = COMPUTER_SPECS.iter().find(|s| s.name == self.name);
        found.unwrap_or(&COMPUTER_SPECS[0])
    }
}

impl Tool for ScreenTool {
    fn spec(&self) -> ToolSpec {
        self.def().tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(self.def().member())
    }

    fn keeps(&self) -> bool {
        true
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        let core = &*self.core;
        Some(match self.name {
            "screen_act" => Box::pin(async { act::access(core, input, cx).await.map_err(|e| *e) }),
            "screen_steps" => {
                Box::pin(async { batch::access(core, input, cx).await.map_err(|e| *e) })
            }
            "clipboard_write" => {
                Box::pin(async { act::clip_access(core, input, cx).await.map_err(|e| *e) })
            }
            "screen_look" => Box::pin(async move { Ok(look::access(input)) }),
            name => Box::pin(async move { Ok(read::access(name, input)) }),
        })
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        let core = &*self.core;
        Box::pin(async move {
            let done = match self.name {
                "screen_read" => read::screen_read(core, input, cx).await,
                "screen_apps" => read::screen_apps(core, input, cx).await,
                "screen_wait" => read::screen_wait(core, input, cx).await,
                "screen_point" => read::screen_point(core, input, cx).await,
                "clipboard_read" => read::clipboard_read(core, cx).await,
                "screen_look" => look::screen_look(core, input, cx).await,
                "screen_act" => act::screen_act(core, cx).await,
                "screen_steps" => batch::screen_steps(core, cx).await,
                _ => act::clipboard_write(core, input, cx).await,
            };
            ToolOutput::Done(done)
        })
    }
}

/// The call ran without its access check, or without the person's allow.
pub(crate) fn unresolved() -> ToolDone {
    ToolDone::error("tool.unresolved", "The call ran without its access check.")
}

/// Rule 22.5: an app by the name the model wrote. Trimmed, `.app` dropped,
/// compared without case with the shown names (`Notes (2)` for a second
/// app of one name), then with the identifiers. An excluded app is
/// refused here, before any other backend call. With `installed`, a name
/// that matches no running app may name an installed one.
pub(crate) async fn named(
    core: &Core,
    cx: &ToolCtx,
    written: &str,
    installed: bool,
) -> Answer<AppWindows> {
    let trimmed = written.trim();
    let lower = trimmed.to_ascii_lowercase();
    let name = match lower.strip_suffix(".app") {
        Some(_) => &trimmed[..trimmed.len() - 4],
        None => trimmed,
    };
    let apps = core.desktop.apps(&cx.session, None).await.map_err(fail)?;
    let shown = shown_names(&apps);
    let hit = (shown.iter().position(|n| n.eq_ignore_ascii_case(name))).or_else(|| {
        apps.iter()
            .position(|a| a.app.id.eq_ignore_ascii_case(name))
    });
    let found = match hit {
        Some(i) => apps[i].clone(),
        None if installed => {
            let more = core
                .desktop
                .apps(&cx.session, Some(name))
                .await
                .map_err(fail)?;
            more.into_iter()
                .next()
                .ok_or_else(|| no_app(name, &shown))?
        }
        None => return no(no_app(name, &shown)),
    };
    if found.excluded {
        let m = format!("{} is on the never-read list.", found.app.name);
        return Err(ToolDone::error(EXCLUDED_APP, &m).into());
    }
    Ok(found)
}

/// The names as `screen_apps` shows them: a second app of one name is
/// `Notes (2)`.
pub(crate) fn shown_names(apps: &[AppWindows]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in apps {
        let same = apps
            .iter()
            .take(out.len())
            .filter(|b| b.app.name == a.app.name)
            .count();
        out.push(match same {
            0 => a.app.name.clone(),
            k => format!("{} ({})", a.app.name, k + 1),
        });
    }
    out
}

/// `computer.no_app`, with the nearest running name at most two edits away.
fn no_app(name: &str, shown: &[String]) -> ToolDone {
    let near = (shown.iter().map(|s| {
        (
            edits(&s.to_ascii_lowercase(), &name.to_ascii_lowercase()),
            s,
        )
    }))
    .filter(|(d, _)| *d <= 2)
    .min_by_key(|(d, _)| *d);
    let quoted = text::cut_name(name);
    let m = match near {
        Some((_, s)) => format!("No app named \"{quoted}\". Did you mean {s}?"),
        None => format!("No app named \"{quoted}\"."),
    };
    ToolDone::error(NO_APP, &m)
}

/// Single-character edits from `a` to `b`.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb))
                .min(row[j] + 1)
                .min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

/// The app a tool works on when none is named: the last app, else the
/// app in front.
pub(crate) async fn default_app(core: &Core, cx: &ToolCtx) -> Answer<AppRef> {
    let last = core.desks.with(&cx.session, |d| d.last_app.clone());
    if let Some(app) = last {
        return Ok(app);
    }
    let apps = core.desktop.apps(&cx.session, None).await.map_err(fail)?;
    let front = apps
        .iter()
        .find(|a| a.front && !a.excluded)
        .or(apps.iter().find(|a| !a.excluded));
    let m = "No app has a window on screen.";
    front
        .map(|a| a.app.clone())
        .ok_or_else(|| Box::new(ToolDone::error(NO_APP, m)))
}
