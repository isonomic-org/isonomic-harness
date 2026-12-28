// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's screen settings (`docs/kits-senses.md`): the list of
//! windows never read, what the helper shows them, and whether its
//! overlays show when they share the screen. The helper keeps all of it;
//! the host checks who asks and validates an entry before it writes the
//! whole list. Nothing here hides an indicator from the person.

use crate::host::{Host, Inner};
use crate::screen::{no_desktop, owner, sense, Screen};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_senses::screen::lists::{listed, EXCLUDED_BY_DEFAULT};
use harness_senses::watch::{
    add_exclusion, parse_exclusion, Exclusion, GlanceAsk, Indicators, ShareState,
};
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// A glance small enough to name the app in front, shown to no one.
const NAME_ONLY: GlanceAsk = GlanceAsk {
    cap: 64,
    reuse_ms: 0,
    flash: false,
};

/// The shell or a first-party app.
fn may_set(caller: &Caller) -> Result<(), HostError> {
    match &caller.scope {
        Scope::Shell => Ok(()),
        Scope::App { kind, .. } if *kind == AppKind::FirstParty => Ok(()),
        Scope::App { .. } => Err(HostError::Unauthorized),
    }
}

impl Inner {
    fn screen_for(&self, caller: &Caller) -> Result<&Arc<Screen>, HostError> {
        may_set(caller)?;
        self.screen.as_ref().ok_or_else(no_desktop)
    }

    /// The list as the helper keeps it.
    async fn entries(screen: &Screen) -> Result<Vec<Exclusion>, HostError> {
        let entries = screen.desktop.exclusions().await.map_err(sense)?;
        let parsed = entries.iter().map(|e| parse_exclusion(e));
        parsed.collect::<Result<_, _>>().map_err(sense)
    }

    /// Add `entry` and write the whole list; true when it was not there.
    async fn exclude(screen: &Screen, entry: Exclusion) -> Result<bool, HostError> {
        let mut list = Self::entries(screen).await?;
        if !add_exclusion(&mut list, entry).map_err(sense)? {
            return Ok(false);
        }
        let entries = list.iter().map(Exclusion::as_entry).collect();
        screen
            .desktop
            .set_exclusions(entries)
            .await
            .map_err(sense)?;
        Ok(true)
    }
}

impl Host {
    /// The person's list of windows never read, as entries.
    pub fn screen_exclusions(&self, caller: &Caller) -> Fut<'_, Vec<String>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let screen = me.screen_for(&caller)?;
            let list = Inner::entries(screen).await?;
            Ok(list.iter().map(Exclusion::as_entry).collect())
        })
    }

    /// Add an entry: an app identifier, or `title:` and a word. Kept
    /// glances it covers leave every watch's ring at once. A present entry
    /// changes nothing; a full list is `computer.exclusions_full`.
    pub fn exclude_screen(&self, caller: &Caller, entry: String) -> Fut<'_, ()> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let screen = me.screen_for(&caller)?;
            let entry = parse_exclusion(&entry).map_err(sense)?;
            Inner::exclude(screen, entry).await.map(|_| ())
        })
    }

    /// Remove an entry. A window excluded by default stays excluded.
    pub fn include_screen(&self, caller: &Caller, entry: String) -> Fut<'_, ()> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let screen = me.screen_for(&caller)?;
            let entry = parse_exclusion(&entry).map_err(sense)?;
            if let Exclusion::App(id) = &entry {
                if listed(EXCLUDED_BY_DEFAULT, id) {
                    let why = "This app is never read, whatever the list says.";
                    return Err(HostError::InvalidInput(why.into()));
                }
            }
            let mut list = Inner::entries(screen).await?;
            list.retain(|e| *e != entry);
            let entries = list.iter().map(Exclusion::as_entry).collect();
            screen.desktop.set_exclusions(entries).await.map_err(sense)
        })
    }

    /// Add the app in front to the list, and say which it was. For the
    /// session's owner. An app already on the list changes nothing.
    pub fn exclude_app_in_use(&self, caller: &Caller, id: &SessionId) -> Fut<'_, String> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let screen = me.screen_for(&caller)?;
            let slot = me.load(&caller, &id).await?;
            if !owner(&caller, &slot) {
                return Err(HostError::Unauthorized);
            }
            let (glance, _) = me
                .glance(screen, &id, NAME_ONLY)
                .await
                .map_err(|(code, line)| HostError::Sense(code, line))?;
            let entry = parse_exclusion(&glance.bundle).map_err(sense)?;
            Inner::exclude(screen, entry).await?;
            Ok(glance.app)
        })
    }

    /// What the helper shows the person now: the eye mark of a watch, the
    /// flash of a read, and whether the overlays show in a share.
    pub fn screen_indicators(&self, caller: &Caller) -> Fut<'_, Indicators> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let screen = me.screen_for(&caller)?;
            screen.desktop.indicators().await.map_err(sense)
        })
    }

    /// Whether the helper's overlays show when the person shares the
    /// screen; the state the helper reports after the change.
    pub fn set_share_visible(&self, caller: &Caller, visible: bool) -> Fut<'_, ShareState> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let screen = me.screen_for(&caller)?;
            screen
                .desktop
                .set_share_visible(visible)
                .await
                .map_err(sense)
        })
    }
}
