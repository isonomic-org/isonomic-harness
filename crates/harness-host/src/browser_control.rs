// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person and the session's browser (`docs/kits-browser.md`): taking
//! over a page and handing it back, which the log records as
//! `browser.person_control`; showing or hiding the window; and the open
//! pages for the app's list. None of it enters a model request.

use crate::api::decide_error;
use crate::host::{Host, Inner};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::future::BoxFuture;
use harness_core::{BrowserControl, Event, SessionId};
use harness_loop::Input as LoopInput;
use harness_policy::{may_answer, UserActionToken};
use harness_toolkit::browser::Surface;
use harness_toolkit::BrowserKit;
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// One open page as the app lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPage {
    /// Its id, like `p1`.
    pub page: String,
    /// Its title.
    pub title: String,
    /// The site it is on.
    pub site: String,
    /// The person signed in to the site in this session.
    pub signed_in: bool,
    /// The person holds the browser on this page.
    pub held: bool,
}

fn no_browser() -> HostError {
    HostError::Tool {
        code: "kit.unavailable".into(),
        message: "No browser is available here.".into(),
    }
}

fn refused(e: harness_toolkit::web::WebError) -> HostError {
    HostError::Tool {
        code: e.code.into(),
        message: e.message,
    }
}

impl Inner {
    /// The browser kit, when the host has one.
    pub(crate) fn browser_kit(&self) -> Option<&BrowserKit> {
        self.kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<BrowserKit>())
    }

    fn surface(&self) -> Result<Arc<dyn Surface>, HostError> {
        self.browser_kit()
            .map(|k| k.surface().clone())
            .ok_or_else(no_browser)
    }
}

impl Host {
    /// The person takes over `page` of the session's browser. The shell,
    /// or the owning app unless it is a View or third-party code; needs a
    /// user-action token for [`Target::BrowserTakeOver`], else
    /// `MissingUserAction` and nothing is written. Writes
    /// `browser.person_control { page, on: true }`.
    pub fn browser_take_over<'a>(
        &'a self,
        caller: &'a Caller,
        session: &'a SessionId,
        page: &'a str,
        token: &'a UserActionToken,
    ) -> Fut<'a, ()> {
        let me = self.0.clone();
        Box::pin(async move {
            let slot = me.load(caller, session).await?;
            may_answer(&caller.scope, &slot.app).map_err(decide_error)?;
            let target = Target::BrowserTakeOver {
                page: page.to_owned(),
            };
            if !me
                .deps
                .scopes
                .verify_action(caller, token, session, &target)
            {
                return Err(HostError::MissingUserAction);
            }
            let surface = me.surface()?;
            surface.hold(session, page).await.map_err(refused)?;
            let control = BrowserControl {
                page: page.to_owned(),
                on: true,
                site: None,
                signed_in: None,
            };
            me.apply(&slot, LoopInput::Notice(Event::BrowserControl(control)))
                .await;
            Ok(())
        })
    }

    /// The person hands the browser back, or the engine reports that the
    /// takeover ended (`signed_in` `None`: whether a secret field got
    /// input says it). Writes `browser.person_control { page, on: false,
    /// site, signed_in }`; with nothing held, writes nothing.
    pub fn browser_hand_back<'a>(
        &'a self,
        caller: &'a Caller,
        session: &'a SessionId,
        signed_in: Option<bool>,
    ) -> Fut<'a, ()> {
        let me = self.0.clone();
        Box::pin(async move {
            let slot = me.load(caller, session).await?;
            may_answer(&caller.scope, &slot.app).map_err(decide_error)?;
            let surface = me.surface()?;
            let Some(released) = surface.release(session).await else {
                return Ok(());
            };
            let control = BrowserControl {
                page: released.page,
                on: false,
                site: Some(released.site),
                signed_in: Some(signed_in.unwrap_or(released.filled_secret)),
            };
            if let Some(kit) = me.browser_kit() {
                kit.controlled(session, &control);
            }
            me.apply(&slot, LoopInput::Notice(Event::BrowserControl(control)))
                .await;
            Ok(())
        })
    }

    /// Show or hide the window of `page`. Showing needs a user-action
    /// token for [`Target::BrowserShow`]; hiding needs none. No event.
    pub fn browser_show<'a>(
        &'a self,
        caller: &'a Caller,
        session: &'a SessionId,
        page: &'a str,
        visible: bool,
        token: Option<&'a UserActionToken>,
    ) -> Fut<'a, ()> {
        let me = self.0.clone();
        Box::pin(async move {
            let slot = me.load(caller, session).await?;
            may_answer(&caller.scope, &slot.app).map_err(decide_error)?;
            if visible {
                let target = Target::BrowserShow {
                    page: page.to_owned(),
                };
                let verified = token
                    .is_some_and(|t| me.deps.scopes.verify_action(caller, t, session, &target));
                if !verified {
                    return Err(HostError::MissingUserAction);
                }
            }
            let surface = me.surface()?;
            surface.show(session, page, visible).await.map_err(refused)
        })
    }

    /// The session's open pages, for the app's list.
    pub fn browser_pages<'a>(
        &'a self,
        caller: &'a Caller,
        session: &'a SessionId,
    ) -> Fut<'a, Vec<BrowserPage>> {
        let me = self.0.clone();
        Box::pin(async move {
            let slot = me.load(caller, session).await?;
            may_answer(&caller.scope, &slot.app).map_err(decide_error)?;
            let kit = me.browser_kit().ok_or_else(no_browser)?;
            let held = kit.surface().held(session);
            let pages = kit.surface().pages(session);
            Ok(pages
                .into_iter()
                .map(|p| BrowserPage {
                    signed_in: kit.signed_in(session, &p.site),
                    held: held.as_deref() == Some(p.page.as_str()),
                    page: p.page,
                    title: p.title,
                    site: p.site,
                })
                .collect())
        })
    }
}
