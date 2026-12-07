// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A scripted browser: pages a test writes as lists of elements, links
//! and buttons that lead from one to another, and one private set of
//! pages per session.

use super::{Acted, Action, OpenPage, Surface, Target, View, MAX_PAGES};
use crate::web::address::{classify, last_two_labels, parse, HostKind};
use crate::web::{WebError, WebResult};
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::browser_errors as code;
use harness_core::SessionId;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Clone, Debug)]
enum Kind {
    Heading,
    Text,
    Link(String),
    Field { secret: bool },
    Button(Option<String>),
    Select(Vec<String>),
}

#[derive(Clone, Debug)]
struct Item {
    kind: Kind,
    name: String,
}

impl Item {
    fn role(&self) -> &'static str {
        match self.kind {
            Kind::Heading => "heading",
            Kind::Text => "paragraph",
            Kind::Link(_) => "link",
            Kind::Field { .. } => "textbox",
            Kind::Button(_) => "button",
            Kind::Select(_) => "combobox",
        }
    }

    fn acts(&self) -> bool {
        !matches!(self.kind, Kind::Heading | Kind::Text)
    }

    fn label(&self) -> String {
        format!("{} \"{}\"", self.role(), self.name)
    }
}

/// A scripted page: a title and its elements, top to bottom.
#[derive(Clone, Debug, Default)]
pub struct Doc {
    title: String,
    items: Vec<Item>,
}

impl Doc {
    /// A page with a title and nothing on it.
    pub fn new(title: &str) -> Self {
        Self {
            title: title.into(),
            items: Vec::new(),
        }
    }

    fn with(mut self, kind: Kind, name: &str) -> Self {
        let name = name.into();
        self.items.push(Item { kind, name });
        self
    }

    /// A heading.
    pub fn heading(self, name: &str) -> Self {
        self.with(Kind::Heading, name)
    }

    /// A paragraph of text.
    pub fn text(self, text: &str) -> Self {
        self.with(Kind::Text, text)
    }

    /// A link to another address.
    pub fn link(self, name: &str, to: &str) -> Self {
        self.with(Kind::Link(to.into()), name)
    }

    /// A text field.
    pub fn field(self, name: &str) -> Self {
        self.with(Kind::Field { secret: false }, name)
    }

    /// A password field: typing into it is refused.
    pub fn secret(self, name: &str) -> Self {
        self.with(Kind::Field { secret: true }, name)
    }

    /// A button; with `to`, clicking it or submitting the page's form
    /// leads there.
    pub fn button(self, name: &str, to: Option<&str>) -> Self {
        self.with(Kind::Button(to.map(str::to_owned)), name)
    }

    /// A list to pick one option from.
    pub fn select(self, name: &str, options: &[&str]) -> Self {
        let options = options.iter().map(|o| (*o).to_owned()).collect();
        self.with(Kind::Select(options), name)
    }
}

struct Tab {
    id: String,
    /// The addresses it has been on; the last is where it is.
    history: Vec<String>,
    /// Counts the page's states: it moves on every navigation.
    state: u64,
    /// The ref of the first element that can be acted on, in this state.
    first_ref: u32,
    /// What was typed or picked, by item.
    values: BTreeMap<usize, String>,
}

#[derive(Default)]
struct Browser {
    opened: u32,
    refs: u32,
    tabs: Vec<Tab>,
}

#[derive(Default)]
struct State {
    docs: BTreeMap<String, Doc>,
    sessions: BTreeMap<SessionId, Browser>,
}

fn err<T>(code: &'static str, message: impl Into<String>) -> WebResult<T> {
    Err(WebError::new(code, message))
}

fn unknown<T>(page: &str) -> WebResult<T> {
    err(
        code::UNKNOWN_PAGE,
        format!("No page {page} is open. Open one with page_open."),
    )
}

fn stale<T>() -> WebResult<T> {
    err(
        code::STALE_REF,
        "That ref is not on the page as it is now. Read the page again with page_read and use a ref from it.",
    )
}

impl State {
    /// The address rules, then whether a page is there.
    fn reach(&self, url: &str) -> WebResult<String> {
        let blocked = |why: &str| err(code::BLOCKED_ADDRESS, why);
        let Ok(parsed) = parse(url) else {
            return blocked(
                "Only full, secure addresses are opened: the address must start with https://.",
            );
        };
        if classify(&parsed.host) == HostKind::Blocked {
            return blocked("Private and local addresses are never opened. Use a public address.");
        }
        if !self.docs.contains_key(&parsed.url) {
            let msg = format!("{} did not load. Check the address.", parsed.url);
            return err(code::FAILED, msg);
        }
        Ok(parsed.url)
    }

    fn tab(&mut self, session: &SessionId, page: &str) -> WebResult<&mut Tab> {
        let tabs = self.sessions.get_mut(session).map(|b| &mut b.tabs);
        match tabs.and_then(|t| t.iter_mut().find(|t| t.id == page)) {
            Some(t) => Ok(t),
            None => unknown(page),
        }
    }

    /// Put the tab on `url`: a new state with fresh refs.
    fn go(&mut self, session: &SessionId, page: &str, url: String, back: bool) {
        let acts = self
            .docs
            .get(&url)
            .map_or(0, |d| d.items.iter().filter(|i| i.acts()).count() as u32);
        let Some(browser) = self.sessions.get_mut(session) else {
            return;
        };
        let first = browser.refs + 1;
        browser.refs += acts;
        if let Some(t) = browser.tabs.iter_mut().find(|t| t.id == page) {
            if back {
                t.history.pop();
            } else {
                t.history.push(url);
            }
            t.state += 1;
            t.first_ref = first;
            t.values.clear();
        }
    }

    fn view(&self, session: &SessionId, page: &str) -> WebResult<View> {
        let tabs = self.sessions.get(session).map(|b| &b.tabs);
        let Some(tab) = tabs.and_then(|t| t.iter().find(|t| t.id == page)) else {
            return unknown(page);
        };
        let address = tab.history.last().cloned().unwrap_or_default();
        let doc = self.docs.get(&address).cloned().unwrap_or_default();
        let mut text = String::new();
        let mut next = tab.first_ref;
        for (i, item) in doc.items.iter().enumerate() {
            let line = match &item.kind {
                Kind::Heading => format!("- heading \"{}\" [level=1]", item.name),
                Kind::Text => format!("- paragraph: {}", item.name),
                _ => {
                    let line = format!("- {} [ref=e{next}]", item.label());
                    next += 1;
                    match tab.values.get(&i) {
                        Some(v) => format!("{line}: {v}"),
                        None => line,
                    }
                }
            };
            text.push_str(&line);
            text.push('\n');
        }
        let host = parse(&address).map(|p| p.host).unwrap_or_default();
        Ok(View {
            page: tab.id.clone(),
            title: doc.title,
            site: last_two_labels(&host),
            address,
            text,
        })
    }

    /// The item a ref names in the tab's present state.
    fn item(&self, address: &str, first_ref: u32, element: &str) -> Option<(usize, Item)> {
        let n: u32 = element.strip_prefix('e')?.parse().ok()?;
        let doc = self.docs.get(address)?;
        let at = n.checked_sub(first_ref)? as usize;
        let mut acting = doc.items.iter().enumerate().filter(|(_, i)| i.acts());
        acting.nth(at).map(|(i, item)| (i, item.clone()))
    }

    fn target(
        &mut self,
        session: &SessionId,
        page: &str,
        element: Option<&str>,
        action: Action,
    ) -> WebResult<Target> {
        let site = self.view(session, page)?.site;
        let tab = self.tab(session, page)?;
        let (state, page, first_ref) = (tab.state, tab.id.clone(), tab.first_ref);
        let here = tab.history.last().cloned().unwrap_or_default();
        let mut target = Target {
            session: session.clone(),
            page,
            site,
            label: "the page".into(),
            element: None,
            state,
        };
        if !action.on_element() {
            return Ok(target);
        }
        let Some(element) = element else {
            let msg = format!("{} needs a ref from the page's text.", action.name());
            return err(code::FAILED, msg);
        };
        let Some((_, item)) = self.item(&here, first_ref, element) else {
            return stale();
        };
        let fits = match (&item.kind, action) {
            (Kind::Field { secret: true }, Action::Type) => {
                return err(
                    code::SECRET_FIELD,
                    "Typing into a password field is not allowed. Ask the person to sign in themselves.",
                )
            }
            (Kind::Field { .. }, Action::Type | Action::Click | Action::Submit) => true,
            (Kind::Select(_), Action::Select | Action::Click) => true,
            (Kind::Link(_), Action::Click) => true,
            (Kind::Button(_), Action::Click | Action::Submit) => true,
            _ => false,
        };
        if !fits {
            let msg = format!("{} cannot take {}.", item.label(), action.name());
            return err(code::FAILED, msg);
        }
        target.label = item.label();
        target.element = Some(element.to_owned());
        Ok(target)
    }

    fn act(&mut self, at: &Target, action: Action, text: &str) -> WebResult<Acted> {
        // The target is resolved again: the page must be as it was.
        let now = self.target(&at.session, &at.page, at.element.as_deref(), action)?;
        if now.state != at.state || now.site != at.site {
            return stale();
        }
        let tab = self.tab(&at.session, &at.page)?;
        let here = tab.history.last().cloned().unwrap_or_default();
        let before = tab.history.iter().rev().nth(1).cloned();
        let first_ref = tab.first_ref;
        let found = at
            .element
            .as_deref()
            .and_then(|e| self.item(&here, first_ref, e));
        let doc = self.docs.get(&here).cloned().unwrap_or_default();
        // Where the page's form leads: its first button that leads anywhere.
        let form = doc.items.iter().find_map(|i| match &i.kind {
            Kind::Button(Some(to)) => Some(to.clone()),
            _ => None,
        });
        let (mut goes, mut value) = (None, None);
        let label = at.label.clone();
        let changed = match (action, found.as_ref().map(|(_, i)| &i.kind)) {
            (Action::Back, _) if before.is_none() => {
                return err(code::FAILED, "There is no earlier page to go back to.")
            }
            (Action::Back, _) => {
                goes = before;
                "Went back.".to_owned()
            }
            (Action::Scroll, _) => {
                let way = if text == "up" { "up" } else { "down" };
                format!("Scrolled {way}.")
            }
            (Action::Click, Some(Kind::Link(to) | Kind::Button(Some(to)))) => {
                goes = Some(to.clone());
                format!("Clicked {label}.")
            }
            (Action::Click, _) => format!("Clicked {label}."),
            (Action::Type, _) => {
                value = Some(text.to_owned());
                format!("Typed into {label}.")
            }
            (Action::Select, Some(Kind::Select(options))) => {
                if !options.iter().any(|o| o == text) {
                    let msg = format!(
                        "{label} has no option \"{text}\". Its options: {}.",
                        options.join(", ")
                    );
                    return err(code::FAILED, msg);
                }
                value = Some(text.to_owned());
                format!("Selected \"{text}\" in {label}.")
            }
            (Action::Submit, Some(Kind::Button(Some(to)))) => {
                goes = Some(to.clone());
                format!("Submitted with {label}.")
            }
            (Action::Submit, _) => {
                goes = form;
                format!("Submitted from {label}.")
            }
            (Action::Select, _) => format!("Nothing was selected in {label}."),
        };
        let mut changed = changed;
        if let Some(to) = goes {
            let to = self.reach(&to)?;
            self.go(&at.session, &at.page, to, action == Action::Back);
        } else if let (Some(v), Some((i, _))) = (value, found) {
            self.tab(&at.session, &at.page)?.values.insert(i, v);
        }
        let view = self.view(&at.session, &at.page)?;
        if view.address != here {
            changed.push_str(&format!(" The page is now {}.", view.address));
        }
        Ok(Acted { changed, view })
    }
}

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
}

impl Surface for ScriptedSurface {
    fn open<'a>(
        &'a self,
        session: &'a SessionId,
        url: &'a str,
        page: Option<&'a str>,
    ) -> BoxFuture<'a, WebResult<View>> {
        let mut st = self.state();
        ready((|| {
            let id = match page {
                Some(p) => st.tab(session, p)?.id.clone(),
                None => {
                    let open = st.sessions.get(session).map_or(0, |b| b.tabs.len());
                    if open >= MAX_PAGES {
                        return err(
                            code::TOO_MANY,
                            format!("{MAX_PAGES} pages are open already. Close one with page_close, or reuse one with `page`."),
                        );
                    }
                    String::new()
                }
            };
            let url = st.reach(url)?;
            let id = if id.is_empty() {
                let browser = st.sessions.entry(session.clone()).or_default();
                browser.opened += 1;
                let id = format!("p{}", browser.opened);
                browser.tabs.push(Tab {
                    id: id.clone(),
                    history: Vec::new(),
                    state: 0,
                    first_ref: 0,
                    values: BTreeMap::new(),
                });
                id
            } else {
                id
            };
            st.go(session, &id, url, false);
            st.view(session, &id)
        })())
    }

    fn read<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<View>> {
        ready(self.state().view(session, page))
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
        ready(self.state().act(at, action, text))
    }

    fn close<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<()>> {
        let mut st = self.state();
        let id = st.tab(session, page).map(|t| t.id.clone());
        ready(id.map(|id| {
            if let Some(b) = st.sessions.get_mut(session) {
                b.tabs.retain(|t| t.id != id);
            }
        }))
    }

    fn pages(&self, session: &SessionId) -> Vec<OpenPage> {
        let st = self.state();
        let ids: Vec<String> = st
            .sessions
            .get(session)
            .map(|b| b.tabs.iter().map(|t| t.id.clone()).collect())
            .unwrap_or_default();
        ids.iter()
            .filter_map(|id| st.view(session, id).ok())
            .map(|v| OpenPage {
                page: v.page,
                title: v.title,
                site: v.site,
            })
            .collect()
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.state().sessions.retain(|s, _| !sessions.contains(s));
        ready(())
    }
}
