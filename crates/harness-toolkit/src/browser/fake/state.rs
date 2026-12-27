// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted browser's state: per session a profile and its pages,
//! each page with its history, refs, values, held dialogs, console and
//! the text it revealed; and the scripted clock.

use super::doc::{Doc, Kind};
use crate::browser::decode::Node;
use crate::browser::text::render;
use crate::browser::{
    Action, ConsoleLine, Dialog, PageEvent, Target, View, DIALOG_MS, IDLE_MS, MAX_CONSOLE,
    MAX_MESSAGE, MAX_PAGES,
};
use crate::web::address::{classify, is_web, last_two_labels, parse, HostKind};
use crate::web::parts::clip;
use crate::web::{SiteRules, WebError, WebResult};
use harness_core::kits::browser_errors as code;
use harness_core::SessionId;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) struct Tab {
    pub(super) id: String,
    /// The addresses it has been on; the last is where it is.
    pub(super) history: Vec<String>,
    /// Counts the page's states: navigations and element list changes.
    pub(super) state: u64,
    /// The ref of the first element that can be acted on, in this state.
    pub(super) first_ref: u32,
    /// What was typed or picked, by item.
    pub(super) values: BTreeMap<usize, String>,
    /// Boxes whose check was flipped, by item.
    pub(super) flipped: BTreeSet<usize>,
    pub(super) dialogs: VecDeque<(Dialog, u64)>,
    pub(super) console: VecDeque<ConsoleLine>,
    pub(super) dropped: bool,
    pub(super) unseen_errors: u32,
    pub(super) blocked: u32,
    /// Text shown later: (when, text).
    pub(super) extras: Vec<(u64, String)>,
    pub(super) shown: usize,
    pub(super) last_used: u64,
    /// What the page did that the next result reports.
    pub(super) events: Vec<PageEvent>,
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) opened: u32,
    pub(super) refs: u32,
    pub(super) tabs: Vec<Tab>,
    /// Pages closed for want of use.
    pub(super) idle: Vec<String>,
    pub(super) held: Option<String>,
    pub(super) storage: Vec<String>,
    pub(super) filled_secret: bool,
    pub(super) shown: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) docs: BTreeMap<String, Doc>,
    pub(super) sessions: BTreeMap<SessionId, Browser>,
    pub(super) sites: BTreeMap<SessionId, SiteRules>,
    pub(super) now: u64,
    pub(super) manual: bool,
    pub(super) connections: Vec<String>,
    pub(super) answers: Vec<String>,
}

pub(super) fn err<T>(code: &'static str, message: impl Into<String>) -> WebResult<T> {
    Err(WebError::new(code, message))
}

pub(super) fn stale<T>() -> WebResult<T> {
    err(
        code::STALE_REF,
        "The page changed. Read it again with page_read.",
    )
}

pub(super) fn held<T>() -> WebResult<T> {
    err(
        code::PERSON_CONTROL,
        "The person is using the browser. Wait for them to hand it back.",
    )
}

impl State {
    pub(super) fn browser(&mut self, session: &SessionId) -> &mut Browser {
        self.sessions.entry(session.clone()).or_default()
    }

    /// Close the pages no call named for [`IDLE_MS`], and dismiss the
    /// dialogs held past [`DIALOG_MS`].
    pub(super) fn sweep(&mut self, session: &SessionId) {
        let now = self.now;
        let Some(b) = self.sessions.get_mut(session) else {
            return;
        };
        let (gone, kept): (Vec<Tab>, Vec<Tab>) = std::mem::take(&mut b.tabs)
            .into_iter()
            .partition(|t| now.saturating_sub(t.last_used) >= IDLE_MS);
        b.tabs = kept;
        for t in gone {
            if b.held.as_deref() == Some(t.id.as_str()) {
                b.held = None;
            }
            b.idle.push(t.id);
        }
        for t in &mut b.tabs {
            let before = t.dialogs.len();
            t.dialogs
                .retain(|(_, at)| now.saturating_sub(*at) < DIALOG_MS);
            let count = (before - t.dialogs.len()) as u32;
            if count > 0 {
                t.events.push(PageEvent::Dismissed { count });
            }
        }
    }

    /// Refuse when the person holds the session's browser.
    pub(super) fn free(&self, session: &SessionId) -> WebResult<()> {
        match self.sessions.get(session).and_then(|b| b.held.as_ref()) {
            Some(_) => held(),
            None => Ok(()),
        }
    }

    pub(super) fn unknown<T>(&self, session: &SessionId, page: &str) -> WebResult<T> {
        let b = self.sessions.get(session);
        if b.is_some_and(|b| b.idle.iter().any(|p| p == page)) {
            return err(
                code::UNKNOWN_PAGE,
                format!("{page} was closed after 30 minutes without use. Open it again."),
            );
        }
        let ids: Vec<&str> = b
            .map(|b| b.tabs.iter().map(|t| t.id.as_str()).collect())
            .unwrap_or_default();
        let open = match ids.is_empty() {
            true => "none".to_owned(),
            false => ids.join(", "),
        };
        err(
            code::UNKNOWN_PAGE,
            format!("No open page is called {page}. Open pages: {open}."),
        )
    }

    /// The tab, counted as used now.
    pub(super) fn tab(&mut self, session: &SessionId, page: &str) -> WebResult<&mut Tab> {
        let now = self.now;
        let found = self
            .sessions
            .get(session)
            .is_some_and(|b| b.tabs.iter().any(|t| t.id == page));
        if !found {
            return self.unknown(session, page);
        }
        let b = self.sessions.get_mut(session).expect("found above");
        let tab = b
            .tabs
            .iter_mut()
            .find(|t| t.id == page)
            .expect("found above");
        tab.last_used = now;
        // Text that appeared since changes the element list.
        let due = tab.extras.iter().filter(|(at, _)| *at <= now).count();
        if due > tab.shown {
            tab.shown = due;
            tab.state += 1;
        }
        Ok(tab)
    }

    pub(super) fn too_many(&self, session: &SessionId) -> WebResult<()> {
        let tabs = self.sessions.get(session).map(|b| &b.tabs);
        let ids: Vec<&str> = tabs.map_or(Vec::new(), |t| t.iter().map(|t| t.id.as_str()).collect());
        if ids.len() < MAX_PAGES {
            return Ok(());
        }
        err(
            code::TOO_MANY,
            format!(
                "Three pages are open: {}. Close one or reuse one with page.",
                ids.join(", ")
            ),
        )
    }

    fn rules(&self, session: &SessionId) -> SiteRules {
        self.sites.get(session).cloned().unwrap_or_default()
    }

    /// The address rules for an address the model gave, then whether a
    /// page is there.
    pub(super) fn reach(&self, session: &SessionId, url: &str) -> WebResult<String> {
        let blocked = || {
            err(
                code::BLOCKED_ADDRESS,
                "Private and local addresses are never opened. Use a public address.",
            )
        };
        if !is_web(url) {
            return blocked();
        }
        let Ok(parsed) = parse(url) else {
            return blocked();
        };
        if classify(&parsed.host) == HostKind::Blocked {
            return blocked();
        }
        if self.rules(session).refuses(&parsed.host) {
            let msg = format!("{} is not allowed here. Use another site.", parsed.host);
            return err(code::SITE_BLOCKED, msg);
        }
        if !self.docs.contains_key(&parsed.url) {
            let msg = format!("{} did not load: nothing is served there.", parsed.url);
            return err(code::FAILED, msg);
        }
        Ok(parsed.url)
    }

    /// Where a page may lead: the address rules, as the page's own words.
    pub(super) fn follow(&self, session: &SessionId, url: &str) -> WebResult<String> {
        let parsed = parse(url).ok().filter(|_| is_web(url));
        let Some(parsed) = parsed.filter(|p| classify(&p.host) != HostKind::Blocked) else {
            return err(
                code::BLOCKED_ADDRESS,
                "The page tried to go to a private or local address.",
            );
        };
        if self.rules(session).refuses(&parsed.host) {
            let msg = format!(
                "The page tried to go to {}, which is not allowed here.",
                parsed.host
            );
            return err(code::SITE_BLOCKED, msg);
        }
        if !self.docs.contains_key(&parsed.url) {
            return err(code::FAILED, format!("{} did not load.", parsed.url));
        }
        Ok(parsed.url)
    }

    /// A new page in the session.
    pub(super) fn new_tab(&mut self, session: &SessionId) -> String {
        let now = self.now;
        let b = self.browser(session);
        b.opened += 1;
        let id = format!("p{}", b.opened);
        b.tabs.push(Tab {
            id: id.clone(),
            history: Vec::new(),
            state: 0,
            first_ref: 0,
            values: BTreeMap::new(),
            flipped: BTreeSet::new(),
            dialogs: VecDeque::new(),
            console: VecDeque::new(),
            dropped: false,
            unseen_errors: 0,
            blocked: 0,
            extras: Vec::new(),
            shown: 0,
            last_used: now,
            events: Vec::new(),
        });
        id
    }

    /// Put the tab on `url`: a new state with fresh refs, the page's
    /// console, its sub-resources checked.
    pub(super) fn go(&mut self, session: &SessionId, page: &str, url: String, back: bool) {
        let doc = self.docs.get(&url).cloned().unwrap_or_default();
        let rules = self.rules(session);
        let mut blocked = 0;
        for r in &doc.requests {
            match parse(r) {
                Ok(p) if is_web(r) && classify(&p.host) != HostKind::Blocked => {
                    if rules.refuses(&p.host) {
                        blocked += 1;
                    } else {
                        self.connections.push(p.host);
                    }
                }
                _ => blocked += 1,
            }
        }
        let acts = doc.items.iter().filter(|i| i.kind.acts()).count() as u32;
        let b = self.browser(session);
        if let Some(value) = &doc.stores {
            b.storage.push(value.clone());
        }
        let first = b.refs + 1;
        b.refs += acts;
        let Some(t) = b.tabs.iter_mut().find(|t| t.id == page) else {
            return;
        };
        if back {
            t.history.pop();
        } else {
            t.history.push(url);
        }
        t.state += 1;
        t.first_ref = first;
        t.values.clear();
        t.flipped.clear();
        t.dialogs.clear();
        t.extras.clear();
        t.shown = 0;
        t.blocked = blocked;
        t.dropped = false;
        t.console.clear();
        t.unseen_errors = 0;
        for (level, text) in doc.console {
            log(t, level, &text);
        }
    }

    /// The doc a tab is on.
    pub(super) fn doc_of(&self, session: &SessionId, page: &str) -> (String, Doc) {
        let tabs = self.sessions.get(session).map(|b| &b.tabs);
        let tab = tabs.and_then(|t| t.iter().find(|t| t.id == page));
        let here = tab
            .and_then(|t| t.history.last().cloned())
            .unwrap_or_default();
        let doc = self.docs.get(&here).cloned().unwrap_or_default();
        (here, doc)
    }

    /// The page's elements as a backend's reader would hand them over.
    pub(super) fn nodes(&self, session: &SessionId, page: &str) -> Vec<Node> {
        let (_, doc) = self.doc_of(session, page);
        let b = self.sessions.get(session);
        let Some(tab) = b.and_then(|b| b.tabs.iter().find(|t| t.id == page)) else {
            return Vec::new();
        };
        let rules = self.rules(session);
        let mut out = Vec::new();
        let mut next = tab.first_ref;
        let mut skip: Option<u8> = None;
        for (i, item) in doc.items.iter().enumerate() {
            let id = item.kind.acts().then(|| {
                next += 1;
                next - 1
            });
            if let Some(d) = skip {
                if item.depth > d {
                    continue;
                }
                skip = None;
            }
            let mut node = Node {
                depth: item.depth,
                role: item.kind.role().into(),
                name: item.name.clone(),
                states: item.states.clone(),
                id,
                ..Node::default()
            };
            match &item.kind {
                Kind::Heading => node.level = Some(1),
                Kind::Field => {
                    let v = tab.values.get(&i).or(item.value.as_ref());
                    node.value = Some(v.cloned().unwrap_or_default());
                }
                Kind::Secret => node.secret = true,
                Kind::Select(options) => {
                    node.options = options.clone();
                    node.value = tab.values.get(&i).or(item.value.as_ref()).cloned();
                }
                Kind::Checkbox => {
                    let on = node.states.iter().any(|s| s == "checked");
                    node.states.retain(|s| s != "checked");
                    if on != tab.flipped.contains(&i) {
                        node.states.push("checked".into());
                    }
                }
                Kind::Frame { site, hidden } => {
                    node.site = site.clone();
                    node.hidden_frame = *hidden;
                    if site.as_deref().is_some_and(|s| rules.refuses(s)) {
                        node.site = Some("blocked site".into());
                        node.name.clear();
                        skip = Some(item.depth);
                    }
                }
                _ => {}
            }
            out.push(node);
        }
        if doc.shows_storage {
            let held = b.map(|b| b.storage.join(", ")).unwrap_or_default();
            let held = if held.is_empty() {
                "nothing".into()
            } else {
                held
            };
            out.push(text_node(&format!("Stored: {held}")));
        }
        for (_, text) in tab.extras.iter().take(tab.shown) {
            out.push(text_node(text));
        }
        out
    }

    /// The page as it is now. A view counts the page's errors as seen.
    pub(super) fn view(&mut self, session: &SessionId, page: &str) -> WebResult<View> {
        self.look(session, page, true)
    }

    /// The page as it is now; with `seen`, its errors count as seen.
    pub(super) fn look(&mut self, session: &SessionId, page: &str, seen: bool) -> WebResult<View> {
        self.tab(session, page)?;
        let text = render(&self.nodes(session, page));
        let (address, doc) = self.doc_of(session, page);
        let host = parse(&address).map(|p| p.host).unwrap_or_default();
        let site = last_two_labels(&host);
        let mut frame_sites: Vec<String> = Vec::new();
        for item in &doc.items {
            if let Kind::Frame { site: Some(s), .. } = &item.kind {
                if *s != site && !frame_sites.contains(s) {
                    frame_sites.push(s.clone());
                }
            }
        }
        let tab = self.tab(session, page)?;
        let view = View {
            page: tab.id.clone(),
            title: doc.title,
            address,
            site,
            text,
            dialog: tab.dialogs.front().map(|(d, _)| d.clone()),
            loading: false,
            blocked: tab.blocked,
            new_errors: match seen {
                true => std::mem::take(&mut tab.unseen_errors),
                false => tab.unseen_errors,
            },
            frame_sites,
        };
        Ok(view)
    }

    /// The item a ref names in the tab's present state, with its index.
    pub(super) fn item(&self, session: &SessionId, page: &str, element: &str) -> Option<usize> {
        let n: u32 = element.strip_prefix('e')?.parse().ok()?;
        let tab = self
            .sessions
            .get(session)?
            .tabs
            .iter()
            .find(|t| t.id == page)?;
        let (_, doc) = self.doc_of(session, page);
        let at = n.checked_sub(tab.first_ref)? as usize;
        let acting = doc.items.iter().enumerate().filter(|(_, i)| i.kind.acts());
        acting.map(|(i, _)| i).nth(at)
    }

    pub(super) fn target(
        &mut self,
        session: &SessionId,
        page: &str,
        element: Option<&str>,
        action: Action,
    ) -> WebResult<Target> {
        self.sweep(session);
        self.free(session)?;
        let view = self.look(session, page, false)?;
        let tab = self.tab(session, page)?;
        let mut target = Target {
            session: session.clone(),
            page: tab.id.clone(),
            site: view.site.clone(),
            within: None,
            label: "the page".into(),
            element: None,
            state: tab.state,
            dialog: None,
        };
        match (&view.dialog, action.answers()) {
            (Some(d), true) => {
                target.label = "dialog".into();
                target.dialog = Some(d.clone());
                return Ok(target);
            }
            (Some(_), false) => {
                return err(
                    code::DIALOG_OPEN,
                    "Answer the dialog first: page_act action=accept or action=dismiss.",
                )
            }
            (None, true) => {
                return err(code::FAILED, format!("No dialog is waiting on {page}."));
            }
            (None, false) => {}
        }
        let element = element.filter(|_| action.on_element());
        let Some(element) = element else {
            if action.needs_ref() {
                return err(code::FAILED, format!("{} needs a ref.", action.name()));
            }
            return Ok(target);
        };
        let Some(i) = self.item(session, page, element) else {
            return stale();
        };
        let (_, doc) = self.doc_of(session, page);
        let item = &doc.items[i];
        let label = item.label();
        let refused = |why: &str| err(code::FAILED, format!("{label} {why}"));
        match (&item.kind, action) {
            (Kind::Secret, Action::Type) => {
                return err(
                    code::SECRET_FIELD,
                    "This field takes a secret. Ask the person to fill it: they can take over the page.",
                )
            }
            (Kind::Field, Action::Type) | (Kind::Select(_), Action::Select) => {}
            (_, Action::Type) => return refused("cannot be typed into."),
            (_, Action::Select) => return refused("cannot be chosen from."),
            (Kind::Link(_), Action::Submit) => return refused("is not in a form."),
            (_, Action::Submit) if doc.form().is_none() => return refused("is not in a form."),
            _ => {}
        }
        if item.states.iter().any(|s| s == "disabled") {
            return refused("is disabled.");
        }
        if let Some(frame) = item.site.clone().filter(|s| *s != view.site) {
            target.within = Some(std::mem::replace(&mut target.site, frame));
        }
        target.label = clip(&label, 80);
        target.element = Some(element.to_owned());
        Ok(target)
    }
}

fn text_node(text: &str) -> Node {
    Node {
        role: "text".into(),
        name: text.into(),
        ..Node::default()
    }
}

/// Keep a console message, the last [`MAX_CONSOLE`] of them.
pub(super) fn log(t: &mut Tab, level: &'static str, text: &str) {
    if level == "error" {
        t.unseen_errors += 1;
    }
    t.console.push_back(ConsoleLine {
        level,
        text: clip(text, MAX_MESSAGE),
        at: String::new(),
    });
    while t.console.len() > MAX_CONSOLE {
        t.console.pop_front();
        t.dropped = true;
    }
}
