// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit and what its tools share. `access` judges only text: the
//! address is read apart, classified and matched against the session's
//! site lists, and an address or query that carries a secret is refused;
//! nothing is looked up before the call is allowed, so a call that is
//! refused or denied sends nothing anywhere. The run counts the request
//! against the rate limit, checks the address once, which pins its
//! network address, and fetches from what it checked. Every result fits
//! the session's cap. The tools themselves are in `read`, `search` and
//! `save`.

mod read;
mod save;
mod search;

use super::address::{addresses_in, classify, parse, HostKind, Parsed};
use super::cache::PageCache;
use super::limit::Window;
use super::parts::clip;
use super::secret::{carries_secret, PrivateValues};
use super::PrivateStore;
use super::{Chosen, Egress, Kept, Recent, SearchProvider, SiteRules, WebError};
use super::{DEFAULT_CAP, MIN_CAP};
use crate::files::{FileSystem, Place};
use crate::grants::{Grants, Standing};
use harness_core::access::{Access, PreviewItem, Scope, Subjects};
use harness_core::kits::{kit_spec, web_errors, KitSpec, WEB_SPECS};
use harness_core::offer::KitMember;
use harness_core::{
    future::BoxFuture, AppId, Effect, Number, Remember, ScopeKind, SessionId, Value,
};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// The fewest bytes of a page's text one part holds.
pub(crate) const MIN_ROOM: usize = 64;
/// The most results a search shows.
pub const MAX_RESULTS: usize = 5;
/// The longest query, in bytes.
pub const MAX_QUERY: usize = 512;
/// The addresses a person wrote that are kept for one session; the
/// oldest goes first.
const SAID: usize = 256;

/// The cap a web or page result works to: the offer's, at most
/// [`DEFAULT_CAP`] and never under [`MIN_CAP`].
pub(crate) fn cap(cx: &ToolCtx) -> usize {
    cx.result_cap
        .unwrap_or(DEFAULT_CAP)
        .clamp(MIN_CAP, DEFAULT_CAP)
}

pub(crate) fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

/// An optional whole number from 1: `Ok(None)` when left out.
pub(crate) fn from_one(input: &Value, key: &str) -> Result<Option<usize>, WebError> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(Number::Unsigned(n))) if *n > 0 => {
            Ok(Some(usize::try_from(*n).unwrap_or(usize::MAX)))
        }
        _ => Err(bad_input(format!("{key} is a whole number from 1."))),
    }
}

/// A call's input is missing a field or has a malformed one.
pub(crate) fn bad_input(message: impl Into<String>) -> WebError {
    WebError::new("tool.input", message)
}

/// The sentence for a part out of range.
pub(crate) fn no_such_part(parts: usize) -> ToolDone {
    let msg = match parts {
        1 => "The page has one part; leave part out.".to_owned(),
        n => format!("The page has {n} parts; part is 1 to {n}."),
    };
    ToolDone::error("tool.input", &msg)
}

/// What is left of `cap` for a page's text beside the `used` bytes of
/// its head and foot and the line that says which part it is. Never
/// under [`MIN_ROOM`], whatever the head and foot take.
pub(crate) fn room(cap: usize, used: usize) -> usize {
    cap.saturating_sub(used).saturating_sub(64).max(MIN_ROOM)
}

pub(crate) fn fail(e: WebError, cap: usize) -> ToolDone {
    ToolDone::error(e.code, &clip(&e.message, cap))
}

pub(crate) fn item(label: &str, value: impl Into<String>) -> PreviewItem {
    PreviewItem {
        label: label.into(),
        value: value.into(),
    }
}

/// A scope of the web: `pages` or `search`.
pub(crate) fn web_scope(id: &str) -> Scope {
    Scope {
        kind: ScopeKind::Web,
        id: id.into(),
        label: if id == "search" {
            "Web search".into()
        } else {
            "Web pages".into()
        },
    }
}

/// An access: never undone, asked about once at a time, adding nothing.
pub(crate) fn access_on(scope: Scope, preview: Vec<PreviewItem>) -> Access {
    Access {
        sensitive: false,
        scope,
        preview,
        reversible: false,
        remember: Remember::Once,
        confined: false,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
    }
}

/// An access to the web.
pub(crate) fn web_access(id: &str, preview: Vec<PreviewItem>) -> Access {
    access_on(web_scope(id), preview)
}

pub(crate) fn unresolved() -> ToolOutput {
    ToolOutput::Done(ToolDone::error(
        "tool.unresolved",
        "The call ran without its access check.",
    ))
}

/// Why an address is refused before anything is looked up.
pub(crate) enum Refused {
    /// It is no web address, or not a secure one: the parser's error.
    Parse(WebError),
    /// A local or private host, by its text.
    Blocked(String),
    /// A host the site lists refuse.
    Site(String),
    /// It carries what looks like a key or token.
    Secret,
}

/// Rules 1.x, 1.9, 3.x and 12.x on an address, in that order.
pub(crate) fn screen(
    url: &str,
    sites: &SiteRules,
    private: &PrivateValues,
) -> Result<Parsed, Refused> {
    let parsed = parse(url).map_err(Refused::Parse)?;
    if classify(&parsed.host) == HostKind::Blocked {
        return Err(Refused::Blocked(parsed.host));
    }
    if sites.refuses(&parsed.host) {
        return Err(Refused::Site(parsed.host));
    }
    if carries_secret(&parsed.url, private) {
        return Err(Refused::Secret);
    }
    Ok(parsed)
}

/// The sentences of the web kit for a refused address.
pub(crate) fn refused_on_web(r: Refused) -> WebError {
    match r {
        Refused::Parse(e) => e,
        Refused::Blocked(host) => WebError::new(
            web_errors::BLOCKED_ADDRESS,
            format!("{host} is a private or local address, which is never read. Use a public address."),
        ),
        Refused::Site(host) => WebError::new(
            web_errors::SITE_BLOCKED,
            format!("{host} is not allowed here. Use another site."),
        ),
        Refused::Secret => WebError::new(
            web_errors::SECRET_IN_ADDRESS,
            "The address carries what looks like a key or token. Secrets are not sent in addresses.",
        ),
    }
}

/// What an address is about, for deny rules: its host and path, without
/// scheme, query or fragment.
pub(crate) fn address_subject(url: &str) -> Subjects {
    match parse(url) {
        Ok(p) => {
            let rest = &p.url["https://".len()..];
            let bare = rest.split(['?', '#']).next().unwrap_or(rest);
            Subjects::Listed(vec![bare.to_owned()])
        }
        Err(_) => Subjects::Unreadable,
    }
}

/// The two standing grants a person's yes to web access issues for `app`:
/// fetch on the web (pages and search) without asking, and act on any
/// site, marked "ask first".
pub fn web_grants(app: &str) -> [Standing; 2] {
    let any = |kind: ScopeKind, label: &str| Scope {
        kind,
        id: "*".into(),
        label: label.into(),
    };
    [
        Standing {
            app: AppId::from(app),
            effect: Effect::IngestsUntrustedContent,
            scope: any(ScopeKind::Web, "The web"),
            ask_first: false,
        },
        Standing {
            app: AppId::from(app),
            effect: Effect::ActsOutward,
            scope: any(ScopeKind::Site, "Any site"),
            ask_first: true,
        },
    ]
}

/// What the host tells the kit when a session is opened or loaded.
#[derive(Clone, Debug, Default)]
pub struct WebOpen {
    /// The session's site lists.
    pub sites: SiteRules,
    /// Whether `page_open` is offered to the session.
    pub browser: bool,
}

/// What one session has in the kit, in memory.
#[derive(Default)]
pub(crate) struct State {
    said: Vec<String>,
    /// The preset's site lists, before the person's are added.
    base: SiteRules,
    pub(crate) open: WebOpen,
    pub(crate) cache: PageCache,
    pub(crate) window: Window,
}

pub(crate) enum Resolved {
    Read {
        app: AppId,
        url: String,
        chosen: Chosen,
        upgraded: bool,
    },
    Search {
        query: String,
        recent: Option<Recent>,
    },
    Save {
        app: AppId,
        url: String,
        chosen: Chosen,
        place: Place,
    },
}

/// The web kit: its tools, and what each session's person wrote, read
/// and may reach.
pub struct WebKit {
    pub(crate) egress: Arc<dyn Egress>,
    pub(crate) search: Option<Arc<dyn SearchProvider>>,
    pub(crate) files: Option<Arc<dyn FileSystem>>,
    pub(crate) grants: Option<Arc<dyn Grants>>,
    state: Mutex<BTreeMap<SessionId, State>>,
    /// What private results showed, shared with the browser kit.
    pub(crate) private: Arc<PrivateStore>,
    /// The person's own refused sites.
    person: Mutex<Vec<String>>,
    pub(crate) kept: Kept<Resolved>,
    /// The kit itself, for its tools when the host asks for them.
    me: std::sync::Weak<WebKit>,
}

impl WebKit {
    /// The kit over an egress service and, when there is one, a search
    /// provider. `save_url` is not registered.
    pub fn new(egress: Arc<dyn Egress>, search: Option<Arc<dyn SearchProvider>>) -> Arc<Self> {
        Self::with_files(egress, search, None, None)
    }

    /// With the file service `save_url` writes through; without it, or
    /// when `egress.saves()` is false, `save_url` is not registered.
    /// `grants` is asked for the web grant when `save_url` resolves, since
    /// the host checks that call's folder scope.
    pub fn with_files(
        egress: Arc<dyn Egress>,
        search: Option<Arc<dyn SearchProvider>>,
        files: Option<Arc<dyn FileSystem>>,
        grants: Option<Arc<dyn Grants>>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            egress,
            search,
            files,
            grants,
            state: Mutex::default(),
            private: Arc::default(),
            person: Mutex::default(),
            kept: Kept::default(),
            me: me.clone(),
        })
    }

    /// Whether `save_url` is registered: a file service, and an egress
    /// service that saves.
    pub(crate) fn saves(&self) -> bool {
        self.files.is_some() && self.egress.saves()
    }

    /// `read_url`; `web_search` with a provider; `save_url` with files.
    pub fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        let saves = self.saves();
        WEB_SPECS
            .iter()
            .filter_map(|s| kit_spec(s.name))
            .filter(|s| s.name != "web_search" || self.search.is_some())
            .filter(|s| s.name != "save_url" || saves)
            .map(|spec| {
                Arc::new(WebTool {
                    spec,
                    kit: self.clone(),
                }) as Arc<dyn Tool>
            })
            .collect()
    }

    /// The kit as its tools hold it.
    pub(crate) fn me(&self) -> Option<Arc<Self>> {
        self.me.upgrade()
    }

    fn all(&self) -> MutexGuard<'_, BTreeMap<SessionId, State>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Work on one session's state, made empty when it has none.
    pub(crate) fn with<T>(&self, session: &SessionId, f: impl FnOnce(&mut State) -> T) -> T {
        f(self.all().entry(session.clone()).or_default())
    }

    /// The session was opened or loaded with these settings; the
    /// person's refused sites are added to its site lists, and no page is
    /// kept from before.
    pub fn opened(&self, session: &SessionId, open: WebOpen) {
        self.with(session, |s| {
            // Match set_person_deny's lock order so opening cannot restore old rules.
            let person = self.person.lock().unwrap_or_else(|e| e.into_inner());
            s.base = open.sites.clone();
            s.open = open;
            s.open.sites = s.base.with_denied_lenient(&person);
            s.cache = PageCache::default();
        });
    }

    /// The person's refused sites are now `deny`, for every session from
    /// its next call; the pages kept for later parts go, since a hop of
    /// one may be refused now. A bad pattern is dropped; the host checks
    /// them first.
    pub fn set_person_deny(&self, deny: Vec<String>) {
        let mut all = self.all();
        for s in all.values_mut() {
            s.open.sites = s.base.with_denied_lenient(&deny);
            s.cache = PageCache::default();
        }
        *self.person.lock().unwrap_or_else(|e| e.into_inner()) = deny;
    }

    /// The session's site lists (empty rules when never opened).
    pub fn sites(&self, session: &SessionId) -> SiteRules {
        let all = self.all();
        all.get(session)
            .map(|s| s.open.sites.clone())
            .unwrap_or_default()
    }

    /// Rules 1.x, 1.9, 3.x and 12.x on an address of `session`, in the
    /// web kit's sentences.
    pub(crate) fn screened(&self, session: &SessionId, url: &str) -> Result<Parsed, WebError> {
        let sites = self.sites(session);
        let checked = self.private.with(session, |p| screen(url, &sites, p));
        checked.map_err(refused_on_web)
    }

    /// The person wrote `text` in a message of `session`: the addresses
    /// in it are theirs to ask for. Only a message the person wrote goes
    /// here, never a tool's result or the model's words.
    pub fn said(&self, session: &SessionId, text: &str) {
        let found = addresses_in(text);
        if found.is_empty() {
            return;
        }
        self.with(session, |s| {
            for url in found {
                s.said.retain(|u| *u != url);
                s.said.push(url);
            }
            let over = s.said.len().saturating_sub(SAID);
            s.said.drain(..over);
        });
    }

    /// Whether the person wrote this address in a message of `session`.
    pub fn wrote(&self, session: &SessionId, url: &str) -> bool {
        let Ok(parsed) = parse(url) else {
            return false;
        };
        let all = self.all();
        all.get(session)
            .is_some_and(|s| s.said.contains(&parsed.url))
    }

    /// Who chose an address of `session`: the person when they wrote it in
    /// a message, else the model.
    pub(crate) fn chosen(&self, session: &SessionId, url: &str) -> Chosen {
        match self.wrote(session, url) {
            true => Chosen::Person,
            false => Chosen::Model,
        }
    }

    /// A tool result with private data was logged: learn its long values,
    /// which are then never sent in an address.
    pub fn saw_private(&self, session: &SessionId, text: &str) {
        self.private.learn(session, text);
    }

    /// An event of `session` was logged: a result of a call that reads
    /// private data, by its tool or by its access, teaches its long values.
    pub fn logged(&self, session: &SessionId, e: &harness_core::SessionEvent) {
        self.private.logged(session, e);
    }

    /// The store of what private results showed, which the host gives to
    /// the browser kit.
    pub fn private_store(&self) -> &Arc<PrivateStore> {
        &self.private
    }

    /// These sessions were purged: what they wrote, read, learned and
    /// resolved goes.
    pub fn forget(&self, sessions: &[SessionId]) {
        self.all().retain(|s, _| !sessions.contains(s));
        self.private.forget(sessions);
        self.kept.forget(sessions);
    }
}

/// One web tool.
pub struct WebTool {
    spec: &'static KitSpec,
    pub(crate) kit: Arc<WebKit>,
}

impl WebTool {
    async fn resolve(&self, input: &Value, cx: &ToolCtx) -> Result<Access, WebError> {
        let (access, resolved) = match self.spec.name {
            "web_search" => self.resolve_search(input, cx)?,
            "save_url" => self.resolve_save(input, cx).await?,
            _ => self.resolve_read(input, cx)?,
        };
        self.kit.kept.put(&cx.session, &cx.call, resolved);
        Ok(access)
    }
}

impl Tool for WebTool {
    fn spec(&self) -> harness_core::ToolSpec {
        self.spec.tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(self.spec.member())
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            let resolved = self.resolve(input, cx).await;
            resolved.map_err(|e| fail(e, cap(cx)))
        }))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let done = match self.kit.kept.take(&cx.session, &cx.call) {
                Some(Resolved::Read {
                    app,
                    url,
                    chosen,
                    upgraded,
                }) if app == cx.app => self.read(input, cx, &url, chosen, upgraded).await,
                Some(Resolved::Search { query, recent }) => self.search(cx, &query, recent).await,
                Some(Resolved::Save {
                    app,
                    url,
                    chosen,
                    place,
                }) if app == cx.app => self.save(cx, &url, chosen, &place).await,
                _ => return unresolved(),
            };
            ToolOutput::Done(done)
        })
    }

    /// `read_url` and `save_url` are about the host and path they reach;
    /// a search is about no address.
    fn subjects(&self, input: &Value, _cx: &ToolCtx) -> Subjects {
        match self.spec.name {
            "web_search" => Subjects::Listed(Vec::new()),
            _ => address_subject(text(input, "url")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_always_has_room_whatever_its_head_takes() {
        assert_eq!(room(MIN_CAP, 400), MIN_CAP - 464);
        assert_eq!(room(MIN_CAP, MIN_CAP - 64 - MIN_ROOM), MIN_ROOM);
        for used in [MIN_CAP - 64, MIN_CAP, MIN_CAP + 1, 5 * MIN_CAP, usize::MAX] {
            assert_eq!(room(MIN_CAP, used), MIN_ROOM, "{used}");
        }
    }

    #[test]
    fn subjects_are_host_and_path() {
        assert_eq!(
            address_subject("HTTPS://Example.org/a/b?q=1#x"),
            Subjects::Listed(vec!["example.org/a/b".into()])
        );
    }
}
