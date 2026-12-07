// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web and browser kits in the host (`docs/kits-web.md`): the
//! services the engine may give, the tools registered over them, the
//! addresses each session's person wrote, and what a purge takes.

use harness_core::kits::SCREEN_NAMES;
use harness_core::{Block, Event, SessionEvent, SessionId, ToolSpec};
use harness_loop::Output;
use harness_toolkit::browser::{BrowserKit, Surface};
use harness_toolkit::web::{Egress, SearchProvider, WebKit};
use harness_tools::Tool;
use std::sync::Arc;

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
}

/// The two kits as the host holds them.
#[derive(Default)]
pub(crate) struct WebKits {
    web: Option<Arc<WebKit>>,
    browser: Option<BrowserKit>,
}

impl WebKits {
    pub(crate) fn new(deps: &WebDeps) -> Self {
        Self {
            web: deps
                .egress
                .clone()
                .map(|e| WebKit::new(e, deps.search.clone())),
            browser: deps.surface.clone().map(BrowserKit::new),
        }
    }

    /// The tools to register: `read_url`, `web_search` when there is a
    /// provider, and the four page tools when there is a browser.
    pub(crate) fn tools(&self) -> Vec<Arc<dyn Tool>> {
        let mut tools: Vec<Arc<dyn Tool>> = self.web.iter().flat_map(|k| k.tools()).collect();
        tools.extend(self.browser.iter().flat_map(BrowserKit::tools));
        tools
    }

    /// The person wrote `content` in a message of `session`: an address
    /// in it is theirs to ask for.
    fn said(&self, session: &SessionId, content: &[Block]) {
        let Some(web) = &self.web else { return };
        for block in content {
            if let Block::Text { text } = block {
                web.said(session, text);
            }
        }
    }

    /// What a session's loop gave for one input. A message counts as
    /// written when its `user` event goes to the log, and only then: one
    /// that was refused, or is still waiting behind a running turn, has
    /// no event, so the addresses kept while a session runs are always
    /// the ones [`Self::replay`] finds in its log.
    pub(crate) fn logged(&self, session: &SessionId, outs: &[Output]) {
        for o in outs {
            if let Output::Event(SessionEvent {
                event: Event::User(user),
                ..
            }) = o
            {
                self.said(session, &user.content);
            }
        }
    }

    /// Whether the person wrote this address in a message of `session`.
    #[cfg(test)]
    pub(crate) fn wrote(&self, session: &SessionId, url: &str) -> bool {
        self.web.as_ref().is_some_and(|w| w.wrote(session, url))
    }

    /// The messages the person wrote in a session's log, when the
    /// session is loaded or forked: only `user` events count.
    pub(crate) fn replay(&self, session: &SessionId, events: &[SessionEvent]) {
        for e in events {
            if let Event::User(user) = &e.event {
                self.said(session, &user.content);
            }
        }
    }

    /// Purged sessions take the addresses their person wrote with them.
    pub(crate) fn forget(&self, sessions: &[SessionId]) {
        if let Some(web) = &self.web {
            web.forget(sessions);
        }
    }

    /// Close the purged sessions' pages and destroy their profiles.
    pub(crate) async fn close(&self, sessions: &[SessionId]) {
        if let Some(browser) = &self.browser {
            browser.forget(sessions).await;
        }
    }
}

/// The first spec that takes a name kept for computer control, which no
/// app's tool may have.
pub(crate) fn kept_name(specs: &[ToolSpec]) -> Option<&str> {
    let kept = |s: &&ToolSpec| SCREEN_NAMES.contains(&s.name.as_str());
    specs.iter().find(kept).map(|s| s.name.as_str())
}
