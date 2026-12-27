// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `read_url` and `web_search`. `access` only reads the address as
//! text: nothing is looked up before the call is allowed, so a call that
//! is refused or denied sends nothing anywhere. The run checks the
//! address once, which pins its network address, and fetches from what
//! it checked; the name is never looked up a second time. Every result
//! fits the session's cap.

use super::address::{addresses_in, classify, parse, HostKind};
use super::parts::{clip, pick};
use super::{Chosen, Egress, Kept, SearchProvider, WebError};
use crate::grants::Standing;
use harness_core::access::{Access, PreviewItem, Scope};
use harness_core::kits::{kit_spec, web_errors, KitSpec, WEB_SPECS};
use harness_core::offer::KitMember;
use harness_core::{
    future::BoxFuture, AppId, Effect, Number, Remember, ScopeKind, SessionId, Value,
};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The default result cap, in bytes, when the capability table gives none.
pub const DEFAULT_CAP: usize = 8 * 1024;
/// The smallest cap the tools work to; a smaller one is raised to it.
pub const MIN_CAP: usize = 1024;
/// The fewest bytes of a page's text one part holds.
pub(crate) const MIN_ROOM: usize = 64;
/// The most results a search shows.
pub const MAX_RESULTS: usize = 5;
/// The addresses a person wrote that are kept for one session; the
/// oldest goes first.
const SAID: usize = 256;

pub(crate) fn cap(cx: &ToolCtx) -> usize {
    cx.result_cap.unwrap_or(DEFAULT_CAP).max(MIN_CAP)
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

/// An access to the web: never undone, asked about once at a time.
pub(crate) fn web_access(id: &str, preview: Vec<PreviewItem>) -> Access {
    Access {
        sensitive: false,
        scope: web_scope(id),
        preview,
        reversible: false,
        remember: Remember::Once,
        confined: false,
        effects: None,
        also: Vec::new(),
    }
}

pub(crate) fn unresolved() -> ToolOutput {
    ToolOutput::Done(ToolDone::error(
        "tool.unresolved",
        "The call ran without its access check.",
    ))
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

enum Resolved {
    /// The app the call was resolved for, the address as it was shown,
    /// and who chose it.
    Read(AppId, String, Chosen),
    Search(String),
}

/// The web kit: its tools, and the addresses each session's person wrote.
pub struct WebKit {
    egress: Arc<dyn Egress>,
    search: Option<Arc<dyn SearchProvider>>,
    said: Mutex<BTreeMap<SessionId, Vec<String>>>,
    kept: Kept<Resolved>,
    /// The kit itself, for its tools when the host asks for them.
    me: std::sync::Weak<WebKit>,
}

impl WebKit {
    /// The kit over an egress service and, when there is one, a search
    /// provider.
    pub fn new(egress: Arc<dyn Egress>, search: Option<Arc<dyn SearchProvider>>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            egress,
            search,
            said: Mutex::default(),
            kept: Kept::default(),
            me: me.clone(),
        })
    }

    /// `read_url`, and `web_search` when the kit has a search provider.
    pub fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        WEB_SPECS
            .iter()
            .filter_map(|s| kit_spec(s.name))
            .filter(|s| s.name != "web_search" || self.search.is_some())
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

    fn said_in(&self) -> std::sync::MutexGuard<'_, BTreeMap<SessionId, Vec<String>>> {
        self.said.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The person wrote `text` in a message of `session`: the addresses
    /// in it are theirs to ask for. Only a message the person wrote goes
    /// here, never a tool's result or the model's words.
    pub fn said(&self, session: &SessionId, text: &str) {
        let found = addresses_in(text);
        if found.is_empty() {
            return;
        }
        let mut all = self.said_in();
        let mine = all.entry(session.clone()).or_default();
        for url in found {
            mine.retain(|u| *u != url);
            mine.push(url);
        }
        let over = mine.len().saturating_sub(SAID);
        mine.drain(..over);
    }

    /// Whether the person wrote this address in a message of `session`.
    pub fn wrote(&self, session: &SessionId, url: &str) -> bool {
        let Ok(parsed) = parse(url) else {
            return false;
        };
        let all = self.said_in();
        all.get(session)
            .is_some_and(|mine| mine.contains(&parsed.url))
    }

    /// These sessions were purged: what they wrote and resolved goes.
    pub fn forget(&self, sessions: &[SessionId]) {
        self.said_in().retain(|s, _| !sessions.contains(s));
        self.kept.forget(sessions);
    }
}

/// One web tool.
pub struct WebTool {
    spec: &'static KitSpec,
    kit: Arc<WebKit>,
}

impl WebTool {
    async fn resolve(&self, input: &Value, cx: &ToolCtx) -> Result<Access, WebError> {
        let (access, resolved) = if self.spec.name == "web_search" {
            let query = text(input, "query");
            if query.is_empty() {
                return Err(bad_input(
                    "web_search needs `query`: the words to search for.",
                ));
            }
            let preview = vec![item("Search for", query)];
            (
                web_access("search", preview),
                Resolved::Search(query.to_owned()),
            )
        } else {
            let url = text(input, "url");
            if url.is_empty() {
                return Err(bad_input(
                    "read_url needs `url`: a full address starting with https://.",
                ));
            }
            from_one(input, "part")?;
            // Only the address's text is judged here. The name is looked
            // up when the call runs, after it is allowed: a lookup made
            // before that would carry a name the model chose out of the
            // machine even for a call the person then denies.
            let parsed = parse(url)?;
            if classify(&parsed.host) == HostKind::Blocked {
                let msg = format!(
                    "{} is a private or local address, which is never read. Use a public address.",
                    parsed.host
                );
                return Err(WebError::new(web_errors::BLOCKED_ADDRESS, msg));
            }
            let chosen = if self.kit.wrote(&cx.session, &parsed.url) {
                Chosen::Person
            } else {
                Chosen::Model
            };
            let preview = vec![item("Address", parsed.url.as_str())];
            (
                web_access("pages", preview),
                Resolved::Read(cx.app.clone(), parsed.url, chosen),
            )
        };
        self.kit.kept.put(&cx.session, &cx.call, resolved);
        Ok(access)
    }

    /// Check the address, which pins its network address, and fetch from
    /// what was checked: one lookup, made only once the call is allowed.
    async fn read(&self, input: &Value, cx: &ToolCtx, url: &str, chosen: Chosen) -> ToolDone {
        let cap = cap(cx);
        let at = match self.kit.egress.check(&cx.app, url).await {
            Ok(at) => at,
            Err(e) => return fail(e, cap),
        };
        let page = match self.kit.egress.read(&at, chosen).await {
            Ok(p) => p,
            Err(e) => return fail(e, cap),
        };
        let mut head = String::new();
        if !page.title.trim().is_empty() {
            head.push_str(&clip(page.title.trim(), 120));
            head.push('\n');
        }
        head.push_str(&clip(&page.url, 300));
        head.push('\n');
        let body = if page.text.is_empty() {
            "The page has no readable text.\n"
        } else {
            &page.text
        };
        let wanted = from_one(input, "part").unwrap_or(None);
        let part = match pick(body, room(cap, head.len()), wanted) {
            Ok(p) => p,
            Err(1) => {
                return ToolDone::error("tool.input", "The page has one part; leave part out.")
            }
            Err(n) => {
                let msg = format!("The page has {n} parts; part is 1 to {n}.");
                return ToolDone::error("tool.input", &msg);
            }
        };
        let mut done = ToolDone::ok(clip(&format!("{head}{}{}", part.line, part.text), cap));
        done.meta = Some(Value::object([
            ("scope", Value::from("pages")),
            ("backend", Value::from(self.kit.egress.backend())),
            ("address", Value::from(page.url.as_str())),
            ("part", Value::from(part.number as u64)),
            ("parts", Value::from(part.of as u64)),
            (
                "chosen_by",
                Value::from(if chosen == Chosen::Person {
                    "person"
                } else {
                    "model"
                }),
            ),
        ]));
        done
    }

    async fn search(&self, cx: &ToolCtx, query: &str) -> ToolDone {
        let cap = cap(cx);
        let Some(provider) = &self.kit.search else {
            return ToolDone::error("kit.unavailable", "Web search is not available here.");
        };
        let mut hits = match provider.search(&cx.app, query, MAX_RESULTS).await {
            Ok(h) => h,
            Err(e) => return fail(e, cap),
        };
        hits.truncate(MAX_RESULTS);
        let meta = Value::object([
            ("scope", Value::from("search")),
            ("backend", Value::from("host")),
            ("query", Value::from(query)),
            ("results", Value::from(hits.len() as u64)),
        ]);
        let mut out = String::new();
        if hits.is_empty() {
            out = format!(
                "No results for \"{}\". Try other words.",
                clip(query, cap / 4)
            );
        }
        // Each result gets an equal share of the cap: the address first,
        // then the title, then as much of the extract as is left.
        let share = (cap - 16) / hits.len().max(1) - 16;
        for (i, h) in hits.iter().enumerate() {
            let address = clip(h.address.trim(), share / 2);
            let title = clip(h.title.trim(), (share - address.len()) / 2);
            let left = share - address.len() - title.len();
            let snippet = clip(
                &h.snippet.split_whitespace().collect::<Vec<_>>().join(" "),
                left,
            );
            out.push_str(&format!("{}. {title}\n   {address}\n   {snippet}\n", i + 1));
        }
        let mut done = ToolDone::ok(clip(&out, cap));
        done.meta = Some(meta);
        done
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
                Some(Resolved::Read(app, url, chosen)) if app == cx.app => {
                    self.read(input, cx, &url, chosen).await
                }
                Some(Resolved::Search(query)) => self.search(cx, &query).await,
                _ => return unresolved(),
            };
            ToolOutput::Done(done)
        })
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
}
