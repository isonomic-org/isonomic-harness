// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser kit (`docs/kits-browser.md`): four page tools over a
//! [`Surface`], something with readable state and numbered elements to
//! act on. A web page is one; a window on a Cell's display is another.
//! The engine implements the service; [`ScriptedSurface`] is the fake,
//! and [`contract`] is the suite every implementation passes.

pub mod contract;
pub mod decode;
pub mod diff;
mod fake;
pub mod report;
pub mod signed;
pub mod text;
mod tools;
mod types;

pub use fake::{Doc, ScriptedSurface};
pub use tools::{act_input, browser_kit, ActInput, BrowserKit, PageTool};
pub use types::*;

use crate::web::{SiteRules, WebError, WebResult};
use harness_core::future::BoxFuture;
use harness_core::kits::browser_errors;
use harness_core::SessionId;

/// A browser for the page tools. Everything it returns is untrusted
/// content. Errors carry [`harness_core::kits::browser_errors`].
///
/// Sessions. A session's profile is made empty at its first `open` and
/// destroyed by `forget`: none of the person's cookies, sign-ins,
/// history, extensions or saved passwords, and nothing of another
/// session; none outlives a restart. At most [`MAX_PAGES`] pages a
/// session, with ids `p1`, `p2` and on, never reused. A page a page opens
/// takes the next id when a slot is free, and is closed when none is. A
/// page no call names for [`IDLE_MS`] is closed, and a later call on it
/// says so. One browser serves every session; every request of every
/// page and frame goes through the engine's egress rules.
///
/// Text. A backend hands its page reader's elements to
/// [`text::render`] and never writes lines itself. What a person cannot
/// see is left out. Refs are unique in a page and stay with an element
/// while it stays; the page's state number rises with every navigation
/// and change of the element list, and an action on an older state or a
/// gone ref is `browser.stale_ref`.
///
/// Settling. No fixed sleep: after an action the call returns once the
/// document is parsed, no recent request runs and the element list has
/// rested for [`QUIET_MS`], at the latest after [`SETTLE_MS`] (after a
/// load [`LOAD_SETTLE_MS`] past its load event); a navigation has
/// [`NAVIGATE_MS`]. A page that did not rest is `View.loading`. Time is
/// the service's own clock. A dropped call ends within 100 ms and leaves
/// the page as it was.
///
/// Dialogs. An alert is closed at once and reported. Confirms, prompts
/// and leave-page dialogs are held, oldest first; while one is held only
/// accept and dismiss act on the page. Over [`MAX_DIALOGS`], or after
/// [`DIALOG_MS`], one is dismissed and reported. Permission prompts are
/// refused and reported.
///
/// Frames and sites. A frame's elements follow its frame line; a frame
/// of another site names it, and an element there targets that site.
/// Limits: [`MAX_FRAMES`], [`MAX_FRAME_LINES`], [`MAX_FRAME_DEPTH`];
/// further and unseen frames are one line. A navigation to a refused
/// address, site or scheme does not happen; refused sub-resources are
/// counted in `View.blocked`.
///
/// Takeover. [`hold`](Self::hold) shows the window and refuses every
/// call of the session but `close` and `pages` with
/// `browser.person_control`, a running one too. Nothing the person types
/// or sees is returned or kept; [`Released`] says only whether a secret
/// field got input. Release raises the page's state number. Closing the
/// held page releases it.
///
/// Downloads and hand-offs. A download is cancelled, an address that
/// would open another application is not followed, a file chooser is
/// closed; each is reported as a [`PageEvent`]. Printing and full-screen
/// requests are ignored.
pub trait Surface: Send + Sync {
    /// Open `url` in a new page, or in `page` when given.
    fn open<'a>(
        &'a self,
        session: &'a SessionId,
        url: &'a str,
        page: Option<&'a str>,
    ) -> BoxFuture<'a, WebResult<View>>;

    /// A page as it is now.
    fn read<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<View>>;

    /// What `action` on `element` of `page` would touch. Refuses an
    /// unknown page, a stale ref, an element that cannot take the action
    /// or is disabled, typing into a secret field, an action that does not
    /// answer a held dialog, and a held browser. Changes nothing.
    fn target<'a>(
        &'a self,
        session: &'a SessionId,
        page: &'a str,
        element: Option<&'a str>,
        action: Action,
    ) -> BoxFuture<'a, WebResult<Target>>;

    /// Do `action` on a resolved target, with `text` for type, select,
    /// press, scroll, wait and a prompt's answer. Refused as stale when the
    /// page changed since the target was resolved.
    fn act<'a>(
        &'a self,
        at: &'a Target,
        action: Action,
        text: &'a str,
    ) -> BoxFuture<'a, WebResult<Acted>>;

    /// Close a page.
    fn close<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<()>>;

    /// The session's open pages, in the order they were opened.
    fn pages(&self, session: &SessionId) -> Vec<OpenPage>;

    /// These sessions ended: close their pages and destroy their
    /// profiles.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()>;

    /// Which backend serves it, for the result's meta.
    fn backend(&self) -> &'static str {
        "host"
    }

    /// The page with `View.text` holding its readable text as rendered
    /// now, in the marked form of the web kit's reader. Suite.
    fn text<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<View>> {
        self.read(session, page)
    }

    /// The page's console since its last navigation. Suite.
    fn console<'a>(
        &'a self,
        session: &'a SessionId,
        page: &'a str,
    ) -> BoxFuture<'a, WebResult<Console>> {
        let _ = (session, page);
        Box::pin(async { Ok(Console::default()) })
    }

    /// The session's site lists: every navigation, frame and sub-resource
    /// is matched against them from now on. Suite.
    fn sites(&self, session: &SessionId, sites: &SiteRules) {
        let _ = (session, sites);
    }

    /// The person takes over `page`: show the window and refuse every
    /// other call of the session with `browser.person_control` until
    /// released. A call that is running returns that error. Suite.
    fn hold<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<()>> {
        let _ = (session, page);
        Box::pin(async {
            Err(WebError::new(
                browser_errors::FAILED,
                "Taking over is not available here.",
            ))
        })
    }

    /// End the takeover; `None` when none was held. Suite.
    fn release<'a>(&'a self, session: &'a SessionId) -> BoxFuture<'a, Option<Released>> {
        let _ = session;
        Box::pin(async { None })
    }

    /// The page the person holds, if any.
    fn held(&self, session: &SessionId) -> Option<String> {
        let _ = session;
        None
    }

    /// Show or hide the window of `page`. Pages stay open either way.
    fn show<'a>(
        &'a self,
        session: &'a SessionId,
        page: &'a str,
        visible: bool,
    ) -> BoxFuture<'a, WebResult<()>> {
        let _ = (session, page, visible);
        Box::pin(async { Ok(()) })
    }
}
