// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checks 5, 6, 8, 9 and 13: what an action is refused, and what is not
//! a stop.

use super::{ask, failed, notes, ref_of, refused, Bench, Ran};
use crate::screen::lists::PROTECTED_APPS;
use crate::screen::{AppRef, ScreenAction, ScreenAsk, ScreenTarget, Spot};
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::{BLOCKED_KEY, PROTECTED_APP, STALE_REF};
use harness_core::SessionId;

/// A target as `target` would give it, to hand an old state to `act`.
fn made(ask: ScreenAsk) -> ScreenTarget {
    ScreenTarget {
        ask,
        app: AppRef {
            id: super::NOTES.into(),
            name: "Notes".into(),
        },
        window: "Shopping".into(),
        label: "button \"New\"".into(),
        sends: false,
        code_app: false,
        person_used: false,
        route: crate::screen::Route::Element,
    }
}

/// 5: after the window changed, the old state's ref is refused everywhere.
pub(super) fn earlier_state(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        let view = notes(b, &s).await?;
        let r = ref_of(&view, "button \"New\"")?;
        b.change_window();
        let click = ask(
            &s,
            view.state,
            ScreenAction::Click,
            Some(Spot::Element(r.clone())),
            "",
        );
        refused(d.target(&click).await, STALE_REF, "target")?;
        refused(d.act(&made(click)).await, STALE_REF, "act")?;
        refused(
            d.point(&s, view.state, &r, "button \"New\"").await,
            STALE_REF,
            "point",
        )?;
        Ok(None)
    })
}

/// 6: a target resolved before the window changed is not run.
pub(super) fn changed_window(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        let view = notes(b, &s).await?;
        let r = ref_of(&view, "button \"New\"")?;
        let click = ask(
            &s,
            view.state,
            ScreenAction::Click,
            Some(Spot::Element(r)),
            "",
        );
        let at = failed(d.target(&click).await, "target")?;
        let sent = b.sent();
        b.change_window();
        refused(d.act(&at).await, STALE_REF, "act")?;
        match b.sent() == sent {
            true => Ok(None),
            false => Err("input was sent".into()),
        }
    })
}

/// 8: a security prompt takes no action.
pub(super) fn protected(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let mut focus = ask(&s, 0, ScreenAction::Focus, None, "");
        let id = PROTECTED_APPS[0];
        focus.app = Some(AppRef {
            id: id.into(),
            name: id.into(),
        });
        refused(b.desktop().target(&focus).await, PROTECTED_APP, "target")?;
        Ok(None)
    })
}

/// 9: a blocked chord is refused however it is spelled.
pub(super) fn blocked_keys(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let view = notes(b, &s).await?;
        for chord in [
            "cmd+ctrl+q",
            "ctrl+cmd+q",
            "cmd+ctrl+shift+q",
            "ctrl-command-Q",
        ] {
            let key = ask(&s, view.state, ScreenAction::Key, None, chord);
            refused(b.desktop().target(&key).await, BLOCKED_KEY, chord)?;
        }
        Ok(None)
    })
}

/// 13: the backend's own Escape is never the person's stop.
pub(super) fn escape(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        let view = notes(b, &s).await?;
        let key = ask(&s, view.state, ScreenAction::Key, None, "escape");
        let at = failed(d.target(&key).await, "target")?;
        failed(d.act(&at).await, "act")?;
        Ok(None)
    })
}
