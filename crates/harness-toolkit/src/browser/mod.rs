// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser kit (`docs/kits-web.md`): four page tools over a
//! [`Surface`], something with readable state and numbered elements to
//! act on. A web page is one; a window on a Cell's display is another.
//! The engine implements the service; [`ScriptedSurface`] is the fake,
//! and [`contract`] is the suite every implementation passes.

pub mod contract;
mod fake;
mod tools;

pub use fake::{Doc, ScriptedSurface};
pub use tools::{browser_kit, BrowserKit, PageTool};

use crate::web::WebResult;
use harness_core::future::BoxFuture;
use harness_core::SessionId;

/// The most pages a session has open.
pub const MAX_PAGES: usize = 3;

/// A page as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The page's id in its session, like `p1`. Never reused.
    pub page: String,
    /// Its title.
    pub title: String,
    /// The address it is on, after redirects.
    pub address: String,
    /// The registered name of the site it is on: the scope of an action.
    pub site: String,
    /// The page as text: one line per element with its role and name,
    /// and for anything that can be acted on a ref, as `[ref=e12]`.
    pub text: String,
}

/// One open page, as a result lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPage {
    /// Its id.
    pub page: String,
    /// Its title.
    pub title: String,
    /// The site it is on.
    pub site: String,
}

/// What `page_act` can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Click an element.
    Click,
    /// Type text into a field.
    Type,
    /// Pick an option of a list.
    Select,
    /// Submit the form an element belongs to.
    Submit,
    /// Go back one page.
    Back,
    /// Scroll the page up or down.
    Scroll,
}

impl Action {
    /// Every action, in the order the spec names them.
    pub const ALL: [Action; 6] = [
        Action::Click,
        Action::Type,
        Action::Select,
        Action::Submit,
        Action::Back,
        Action::Scroll,
    ];

    /// The name the model gives.
    pub fn name(self) -> &'static str {
        match self {
            Action::Click => "click",
            Action::Type => "type",
            Action::Select => "select",
            Action::Submit => "submit",
            Action::Back => "back",
            Action::Scroll => "scroll",
        }
    }

    /// An action by name.
    pub fn named(name: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.name() == name)
    }

    /// Whether it acts on one element; back and scroll act on the page.
    pub fn on_element(self) -> bool {
        !matches!(self, Action::Back | Action::Scroll)
    }

    /// Whether it needs text: what to type, or the option to pick.
    pub fn takes_text(self) -> bool {
        matches!(self, Action::Type | Action::Select)
    }
}

/// What an action will touch, resolved before the person is asked: the
/// page as it was then, the site it is on and the element's label. The
/// action runs on this and is refused when the page has changed since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The session whose page it is.
    pub session: SessionId,
    /// The page.
    pub page: String,
    /// The site the page is on: the scope of the action.
    pub site: String,
    /// The element, as the person is shown it: its role and name.
    pub label: String,
    /// The element's ref; none for back and scroll.
    pub element: Option<String>,
    /// Which state of the page the ref belongs to, as the service counts
    /// it. Opaque to the tools.
    pub state: u64,
}

/// What an action did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acted {
    /// One sentence: what changed.
    pub changed: String,
    /// The page after it, with fresh refs.
    pub view: View,
}

/// A browser for the page tools. Everything it returns is untrusted
/// content. Errors carry [`harness_core::kits::browser_errors`].
///
/// A session has its own private profile, with none of the person's
/// cookies, sign-ins or history, and at most [`MAX_PAGES`] pages. Nothing
/// one session stores is readable by another, and [`forget`](Self::forget)
/// destroys it. There are no downloads, uploads, file dialogs, clipboard,
/// camera, microphone or location. All traffic obeys the web kit's
/// address rules. Refs belong to a page's latest text: one from before
/// the page changed is refused as stale.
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
    /// unknown page, a stale ref, an element that cannot take the action,
    /// and typing into a password field. Changes nothing.
    fn target<'a>(
        &'a self,
        session: &'a SessionId,
        page: &'a str,
        element: Option<&'a str>,
        action: Action,
    ) -> BoxFuture<'a, WebResult<Target>>;

    /// Do `action` on a resolved target, with `text` for type, select and
    /// scroll. Refused as stale when the page changed since the target
    /// was resolved.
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
}
