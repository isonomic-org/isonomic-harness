// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web and browser kits in the host (`docs/kits-web.md`): the
//! services the engine may give through the deprecated `Deps.web`, what a
//! session's kits are told when it is opened or loaded (its site lists,
//! whether `page_open` is offered, the values private results showed,
//! which the browser kit checks too),
//! the person's own refused sites, and the names no app's tool may take.

use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::future::BoxFuture;
use harness_core::kits::sites::check_sites;
use harness_core::kits::SCREEN_NAMES;
use harness_core::{CallId, DeltaKind, Event, LiveDelta, SessionEvent, SessionId, ToolSpec};
use harness_loop::Output;
use harness_policy::UserActionToken;
use harness_preset::Preset;
use harness_toolkit::browser::{BrowserKit, Surface};
use harness_toolkit::web::{Egress, SearchProvider, SiteRules, WebKit, WebOpen};
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The services behind the web and browser kits. Each is optional: a
/// host without one registers none of its tools, so they are never
/// offered.
#[derive(Clone, Default)]
pub struct WebDeps {
    /// Reading pages, for `read_url`; `None` registers no web tool.
    pub egress: Option<Arc<dyn Egress>>,
    /// Web search, for `web_search`; `None` registers no search tool.
    /// Needs `egress`: the web kit is one kit.
    pub search: Option<Arc<dyn SearchProvider>>,
    /// A browser, for the page tools; `None` registers none of them.
    pub surface: Option<Arc<dyn Surface>>,
    /// The person's own refused sites at start; changed with
    /// [`Host::set_web_deny`].
    pub deny: Vec<String>,
}

/// The first spec that takes a name kept for computer control, which no
/// app's tool may have.
pub(crate) fn kept_name(specs: &[ToolSpec]) -> Option<&str> {
    let kept = |s: &&ToolSpec| SCREEN_NAMES.contains(&s.name.as_str());
    specs.iter().find(kept).map(|s| s.name.as_str())
}

/// The browser kit checks page addresses against the web kit's private
/// values: one store, which the web kit is told every logged event of.
pub(crate) fn share_private(kits: &[Arc<dyn harness_tools::Kit>]) {
    let any = || kits.iter().filter_map(|k| k.as_any());
    let web = any().find_map(|a| a.downcast_ref::<WebKit>());
    let browser = any().find_map(|a| a.downcast_ref::<BrowserKit>());
    if let (Some(web), Some(browser)) = (web, browser) {
        browser.share_private(web.private_store().clone());
    }
}

/// Serialize session setup and rule changes, including browser-only hosts.
pub(crate) struct SitePolicy {
    deny: Vec<String>,
    presets: std::collections::BTreeMap<SessionId, SiteRules>,
}

impl SitePolicy {
    #[allow(deprecated)]
    pub(crate) fn new(deps: &crate::Deps, kits: &[Arc<dyn harness_tools::Kit>]) -> Self {
        let deny = deps.web.deny.clone();
        if !deny.is_empty() {
            if let Some(web) = kits
                .iter()
                .find_map(|k| k.as_any()?.downcast_ref::<WebKit>())
            {
                web.set_person_deny(deny.clone());
            }
        }
        Self {
            deny,
            presets: Default::default(),
        }
    }

    fn browser_sites(&self, id: &SessionId) -> SiteRules {
        self.presets
            .get(id)
            .cloned()
            .unwrap_or_default()
            .with_denied_lenient(&self.deny)
    }

    pub(crate) fn forget(&mut self, ids: &[SessionId]) {
        for id in ids {
            self.presets.remove(id);
        }
    }
}

impl Inner {
    /// The web kit, when the host has one.
    pub(crate) fn web_kit(&self) -> Option<&WebKit> {
        self.kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<WebKit>())
    }

    /// A session was created or loaded, or forked from `from`: every kit
    /// opens it, and the web kit learns its site lists and whether
    /// `page_open` is offered.
    pub(crate) fn open_kits(
        &self,
        session: &SessionId,
        from: Option<&SessionId>,
        log: &[SessionEvent],
        (preset, cfg): (&Preset, &harness_loop::Config),
    ) {
        self.opened(session, from, log);
        // A preset with a bad pattern never loads, so this holds.
        let sites = SiteRules::new(&preset.web.allow, &preset.web.deny).unwrap_or_default();
        let offered = |name: &str| {
            cfg.tools
                .iter()
                .chain(&cfg.findable)
                .any(|t| t.name == name)
        };
        let mut policy = lock(&self.site_policy);
        if let Some(kit) = self.web_kit() {
            let browser = offered("page_open");
            let sites = sites.clone();
            kit.opened(session, WebOpen { sites, browser });
        }
        if let Some(kit) = self.browser_kit() {
            let sites = match self.web_kit() {
                Some(web) => web.sites(session),
                None => {
                    policy.presets.insert(session.clone(), sites);
                    policy.browser_sites(session)
                }
            };
            // A log whose last takeover was not handed back counts as
            // handed back: the pages are gone after a restart.
            kit.opened(session, &sites, log);
            kit.saves(session, offered("save_url"));
        }
    }

    /// What a session's loop gave: the web kit sees every logged event,
    /// so a result that read private data teaches its values.
    pub(crate) fn web_logged(&self, session: &SessionId, outs: &[Output]) {
        let Some(kit) = self.web_kit() else {
            return;
        };
        for o in outs {
            if let Output::Event(e) = o {
                kit.logged(session, e);
                if let (Event::BrowserControl(c), Some(b)) = (&e.event, self.browser_kit()) {
                    b.controlled(session, c);
                }
            }
        }
    }

    /// The activity line of a page tool call, as a live delta: before it
    /// runs, and with `after` (`done` or `failed`) once it has a result.
    /// Never logged, never in a request.
    pub(crate) fn activity(&self, slot: &Slot, call: &CallId, tool: &str, after: Option<&str>) {
        let Some(line) = self.browser_kit().and_then(|k| k.line(&slot.id, call)) else {
            return;
        };
        let text = match after {
            Some(a) => format!("{line}: {a}"),
            None => line,
        };
        let at = {
            let lp = lock(&slot.lp);
            let events = lp.events();
            let after_seq = events.last().map(|e| e.seq);
            let made = events.iter().rev().find(|e| match &e.event {
                Event::ToolCall(c) => c.call == *call,
                _ => false,
            });
            made.and_then(|e| Some((e.turn.clone()?, e.step.clone()?, after_seq?)))
        };
        let Some((turn, step, after_seq)) = at else {
            return;
        };
        slot.hub.delta(&LiveDelta {
            session: slot.id.clone(),
            turn,
            step,
            after_seq,
            block: 0,
            kind: DeltaKind::Activity,
            text,
            call: Some(call.clone()),
            tool: Some(tool.to_owned()),
        });
    }
}

impl Host {
    /// Replace the person's refused sites, for every session from its
    /// next call. `session` is the one the person changed them in, which
    /// the token was minted for. Errors: `MissingUserAction` without a
    /// token for [`Target::WebDeny`]; `InvalidInput` with the text of a
    /// bad pattern.
    pub fn set_web_deny<'a>(
        &'a self,
        caller: &'a Caller,
        session: &'a SessionId,
        deny: Vec<String>,
        token: &'a UserActionToken,
    ) -> Fut<'a, ()> {
        let me = self.0.clone();
        Box::pin(async move {
            me.load(caller, session).await?;
            if !me
                .deps
                .scopes
                .verify_action(caller, token, session, &Target::WebDeny)
            {
                return Err(HostError::MissingUserAction);
            }
            check_sites(&deny, "deny").map_err(HostError::InvalidInput)?;
            let mut policy = lock(&me.site_policy);
            policy.deny = deny;
            let web = me.web_kit();
            if let Some(kit) = web {
                kit.set_person_deny(policy.deny.clone());
            }
            if let Some(browser) = me.browser_kit() {
                browser.resite(|s| web.map_or_else(|| policy.browser_sites(s), |kit| kit.sites(s)));
            }
            Ok(())
        })
    }
}
