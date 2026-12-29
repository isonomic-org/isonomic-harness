// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A scripted browser: pages a test writes as lists of elements that
//! lead from one to another, one private profile per session, and a
//! scripted clock. A call that takes time waits for the clock; the clock
//! jumps ahead by itself unless a test holds it to move it by hand.

mod doc;
mod script;
mod state;

pub use doc::Doc;
pub(crate) use script::wait_words;

use super::{Acted, Action, Console, OpenPage, Released, Surface, Target, View};
use crate::web::address::parse;
use crate::web::{SiteRules, WebResult};
use harness_core::future::{ready, BoxFuture};
use harness_core::SessionId;
use state::{err, State};
use std::sync::Mutex;
use std::task::Poll;

/// A scripted browser over the pages a test serves.
#[derive(Default)]
pub struct ScriptedSurface {
    state: Mutex<State>,
}

impl ScriptedSurface {
    /// A browser with no pages to open.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Serve `doc` at `url`.
    pub fn serve(&self, url: &str, doc: Doc) {
        let key = parse(url).map_or_else(|_| url.to_owned(), |p| p.url);
        self.state().docs.insert(key, doc);
    }

    /// How many sessions have a profile.
    pub fn profiles(&self) -> usize {
        self.state().sessions.len()
    }

    /// The scripted clock, in milliseconds.
    pub fn now(&self) -> u64 {
        self.state().now
    }

    /// Move the clock on.
    pub fn advance(&self, ms: u64) {
        self.state().now += ms;
    }

    /// Hold the clock: calls that take time wait for [`advance`](Self::advance).
    pub fn hold_clock(&self) {
        self.state().manual = true;
    }

    /// The hosts sub-resources were fetched from, in order.
    pub fn connections(&self) -> Vec<String> {
        self.state().connections.clone()
    }

    /// The answers prompts were given, in order.
    pub fn answers(&self) -> Vec<String> {
        self.state().answers.clone()
    }

    /// The person, holding the browser, typed into a secret field.
    pub fn person_fills_secret(&self, session: &SessionId) {
        self.state().browser(session).filled_secret = true;
    }

    /// Whether a page's window is shown.
    pub fn shown(&self, session: &SessionId, page: &str) -> bool {
        let st = self.state();
        st.sessions
            .get(session)
            .is_some_and(|b| b.shown.contains(page))
    }

    /// A call that ends at `until` by the clock, then runs `then`.
    fn gate<'a, T: Send + 'a>(
        &'a self,
        until: u64,
        then: impl FnOnce(&mut State) -> T + Send + 'a,
    ) -> BoxFuture<'a, T> {
        let mut then = Some(then);
        Box::pin(std::future::poll_fn(move |cx| {
            let mut st = self.state();
            if st.now < until && !st.manual {
                st.now = until;
            }
            if st.now < until {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            let f = then.take().expect("a call is not polled after it ended");
            Poll::Ready(f(&mut st))
        }))
    }
}

impl Surface for ScriptedSurface {
    fn open<'a>(
        &'a self,
        session: &'a SessionId,
        url: &'a str,
        page: Option<&'a str>,
    ) -> BoxFuture<'a, WebResult<View>> {
        let mut st = self.state();
        let start = (|| {
            st.sweep(session);
            st.free(session)?;
            match page {
                Some(p) => {
                    st.tab(session, p)?;
                }
                None => st.too_many(session)?,
            }
            let url = st.reach(session, url)?;
            let doc = st.docs.get(&url);
            let load = doc.map_or(0, |d| d.load_ms);
            let restless = doc.is_some_and(|d| d.restless);
            Ok((url, load, restless))
        })();
        let (url, load, restless) = match start {
            Ok(s) => s,
            Err(e) => return ready(Err(e)),
        };
        // A page that never rests is given its bound past the load.
        let settle = if restless { super::LOAD_SETTLE_MS } else { 0 };
        let until = st.now + load.min(super::NAVIGATE_MS) + settle;
        drop(st);
        let page = page.map(str::to_owned);
        self.gate(until, move |st| {
            st.free(session)?;
            if load > super::NAVIGATE_MS {
                return err(
                    harness_core::kits::browser_errors::FAILED,
                    format!("{url} did not load in 30 s."),
                );
            }
            let id = match page {
                Some(p) => st.tab(session, &p)?.id.clone(),
                None => st.new_tab(session),
            };
            st.go(session, &id, url, false);
            let mut view = st.view(session, &id)?;
            view.loading = restless;
            Ok(view)
        })
    }

    fn read<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<View>> {
        let mut st = self.state();
        st.sweep(session);
        ready(st.free(session).and_then(|()| st.view(session, page)))
    }

    fn target<'a>(
        &'a self,
        session: &'a SessionId,
        page: &'a str,
        element: Option<&'a str>,
        action: Action,
    ) -> BoxFuture<'a, WebResult<Target>> {
        ready(self.state().target(session, page, element, action))
    }

    fn act<'a>(
        &'a self,
        at: &'a Target,
        action: Action,
        text: &'a str,
    ) -> BoxFuture<'a, WebResult<Acted>> {
        let plan = self.state().plan(at, action, text);
        match plan {
            Ok(plan) => self.gate(plan.until, move |st| st.finish(at, action, text, plan)),
            Err(e) => ready(Err(e)),
        }
    }

    fn close<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<()>> {
        let mut st = self.state();
        st.sweep(session);
        let id = st.tab(session, page).map(|t| t.id.clone());
        ready(id.map(|id| {
            if let Some(b) = st.sessions.get_mut(session) {
                b.tabs.retain(|t| t.id != id);
                if b.held.as_deref() == Some(id.as_str()) {
                    b.held = None;
                }
            }
        }))
    }

    fn pages(&self, session: &SessionId) -> Vec<OpenPage> {
        let mut st = self.state();
        st.sweep(session);
        self.pages_of(&st, session)
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        let mut st = self.state();
        st.sessions.retain(|s, _| !sessions.contains(s));
        st.sites.retain(|s, _| !sessions.contains(s));
        ready(())
    }

    fn text<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<View>> {
        let mut st = self.state();
        st.sweep(session);
        let view = st.free(session).and_then(|()| st.view(session, page));
        let (_, doc) = st.doc_of(session, page);
        ready(view.map(|mut v| {
            v.text = match doc.readable {
                Some(t) => format!("{}\n", t.trim_end()),
                None => doc
                    .items
                    .iter()
                    .filter(|i| i.kind.role() == "heading" || i.kind.role() == "text")
                    .map(|i| format!("{}\n", i.name))
                    .collect(),
            };
            v
        }))
    }

    fn console<'a>(
        &'a self,
        session: &'a SessionId,
        page: &'a str,
    ) -> BoxFuture<'a, WebResult<Console>> {
        let mut st = self.state();
        st.sweep(session);
        let tab = st.free(session).and_then(|()| st.tab(session, page));
        ready(tab.map(|t| Console {
            lines: t.console.iter().cloned().collect(),
            dropped: t.dropped,
        }))
    }

    fn sites(&self, session: &SessionId, sites: &SiteRules) {
        self.state().sites.insert(session.clone(), sites.clone());
    }

    fn hold<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<()>> {
        let mut st = self.state();
        st.sweep(session);
        let id = st.tab(session, page).map(|t| t.id.clone());
        ready(id.map(|id| {
            let b = st.browser(session);
            b.shown.insert(id.clone());
            b.held = Some(id);
        }))
    }

    fn release<'a>(&'a self, session: &'a SessionId) -> BoxFuture<'a, Option<Released>> {
        let mut st = self.state();
        let b = st.browser(session);
        let filled_secret = std::mem::take(&mut b.filled_secret);
        let Some(page) = b.held.take() else {
            return ready(None);
        };
        if let Some(t) = b.tabs.iter_mut().find(|t| t.id == page) {
            t.state += 1;
        }
        let site = self
            .pages_of(&st, session)
            .into_iter()
            .find(|p| p.page == page)
            .map(|p| p.site)
            .unwrap_or_default();
        ready(Some(Released {
            page,
            site,
            filled_secret,
        }))
    }

    fn held(&self, session: &SessionId) -> Option<String> {
        self.state().sessions.get(session)?.held.clone()
    }

    fn show<'a>(
        &'a self,
        session: &'a SessionId,
        page: &'a str,
        visible: bool,
    ) -> BoxFuture<'a, WebResult<()>> {
        let mut st = self.state();
        st.sweep(session);
        let id = st
            .free(session)
            .and_then(|()| st.tab(session, page).map(|t| t.id.clone()));
        ready(id.map(|id| {
            let b = st.browser(session);
            match visible {
                true => b.shown.insert(id),
                false => b.shown.remove(&id),
            };
        }))
    }
}

impl ScriptedSurface {
    fn pages_of(&self, st: &State, session: &SessionId) -> Vec<OpenPage> {
        let ids: Vec<String> = st
            .sessions
            .get(session)
            .map(|b| b.tabs.iter().map(|t| t.id.clone()).collect())
            .unwrap_or_default();
        ids.iter()
            .map(|id| {
                let (address, doc) = st.doc_of(session, id);
                let host = parse(&address).map(|p| p.host).unwrap_or_default();
                OpenPage {
                    page: id.clone(),
                    title: doc.title,
                    site: crate::web::address::last_two_labels(&host),
                }
            })
            .collect()
    }
}
