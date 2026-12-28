// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The four page tools over a [`Surface`]. Opening, reading and closing
//! act on the web; `page_act` acts on the site its element is on when the
//! call is made, and the access step resolves that site and the element
//! before the person is asked. Every result ends with the session's open
//! pages and fits the session's cap.

mod act;
mod resolve;
mod show;

pub use resolve::{act_input, ActInput};

use super::signed::signed_in;
use super::text::Show;
use super::{Surface, Target};
use crate::web::tools::{cap, fail, from_one, text, unresolved};
use crate::web::{Kept, PrivateStore, SiteRules, WebError};
use harness_core::kits::{kit_spec, KitSpec, BROWSER_SPECS};
use harness_core::offer::KitMember;
use harness_core::{future::BoxFuture, BrowserControl, CallId, SessionEvent, SessionId, Value};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use show::{console_view, view_body, Framed};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

/// What the kit keeps about one session, in memory.
#[derive(Default)]
pub(super) struct Session {
    /// The sites the person signed in to.
    pub(super) signed: BTreeSet<String>,
    /// The session's site lists.
    pub(super) sites: SiteRules,
    /// The last page text sent, by page.
    pub(super) last: BTreeMap<String, String>,
    /// The other sites whose frames the last view of a page held.
    pub(super) frames: BTreeMap<String, Vec<String>>,
    /// Whether the session is offered `save_url`.
    pub(super) saves: bool,
    /// The activity lines of recent calls.
    pub(super) lines: VecDeque<(CallId, String)>,
}

/// What the kit and its tools share.
pub(super) struct Shared {
    pub(super) surface: Arc<dyn Surface>,
    pub(super) kept: Kept<Target>,
    sessions: Mutex<BTreeMap<SessionId, Session>>,
    /// What private results showed: the web kit's store once the host
    /// shares it, else the kit's own.
    private: Mutex<Arc<PrivateStore>>,
}

impl Shared {
    pub(super) fn with<T>(&self, session: &SessionId, f: impl FnOnce(&mut Session) -> T) -> T {
        let mut all = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(session.clone()).or_default())
    }

    /// The private values the kit checks addresses against.
    pub(super) fn private(&self) -> Arc<PrivateStore> {
        self.private
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// One page tool.
pub struct PageTool {
    spec: &'static KitSpec,
    kit: Arc<Shared>,
}

/// The browser kit: its tools, what each open call resolved, and what it
/// knows of each session.
pub struct BrowserKit {
    kit: Arc<Shared>,
}

impl BrowserKit {
    /// The kit over a surface.
    pub fn new(surface: Arc<dyn Surface>) -> Self {
        let kit = Arc::new(Shared {
            surface,
            kept: Kept::default(),
            sessions: Mutex::default(),
            private: Mutex::default(),
        });
        Self { kit }
    }

    /// The four page tools, in the specs' order.
    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.tools_for(false)
    }

    /// All four tools, or the three without `page_act` for a helper.
    pub fn tools_for(&self, helper: bool) -> Vec<Arc<dyn Tool>> {
        BROWSER_SPECS
            .iter()
            .filter(|s| !(helper && s.name == "page_act"))
            .filter_map(|s| kit_spec(s.name))
            .map(|spec| {
                Arc::new(PageTool {
                    spec,
                    kit: self.kit.clone(),
                }) as Arc<dyn Tool>
            })
            .collect()
    }

    /// The session was opened or loaded: its site lists and its log.
    pub fn opened(&self, session: &SessionId, sites: &SiteRules, events: &[SessionEvent]) {
        let signed = signed_in(events);
        self.kit.with(session, |s| {
            s.sites = sites.clone();
            s.signed.extend(signed);
        });
        self.kit.surface.sites(session, sites);
    }

    /// The site lists changed (the person's refused sites): each session
    /// the kit knows takes `rules` of it, and so does the surface.
    pub fn resite(&self, rules: impl Fn(&SessionId) -> SiteRules) {
        let ids: Vec<SessionId> = {
            let all = self.kit.sessions.lock().unwrap_or_else(|e| e.into_inner());
            all.keys().cloned().collect()
        };
        for id in ids {
            let sites = rules(&id);
            self.kit.with(&id, |s| s.sites = sites.clone());
            self.kit.surface.sites(&id, &sites);
        }
    }

    /// A `browser.person_control` event was logged.
    pub fn controlled(&self, session: &SessionId, control: &BrowserControl) {
        if let (false, Some(true), Some(site)) = (control.on, control.signed_in, &control.site) {
            self.kit.with(session, |s| s.signed.insert(site.clone()));
        }
    }

    /// Whether the session is signed in to `site`.
    pub fn signed_in(&self, session: &SessionId, site: &str) -> bool {
        self.kit.with(session, |s| s.signed.contains(site))
    }

    /// The activity line kept for a call at its access step.
    pub fn line(&self, session: &SessionId, call: &CallId) -> Option<String> {
        self.kit.with(session, |s| {
            let found = s.lines.iter().rev().find(|(c, _)| c == call);
            found.map(|(_, l)| l.clone())
        })
    }

    /// Whether the session is offered `save_url`.
    pub fn saves(&self, session: &SessionId, offered: bool) {
        self.kit.with(session, |s| s.saves = offered);
    }

    /// Check page addresses against `store`, the web kit's private values,
    /// and teach it the results of calls whose access reads private data.
    pub fn share_private(&self, store: Arc<PrivateStore>) {
        *self.kit.private.lock().unwrap_or_else(|e| e.into_inner()) = store;
    }

    /// The surface, for the host's control calls.
    pub fn surface(&self) -> &Arc<dyn Surface> {
        &self.kit.surface
    }

    /// These sessions were purged: their pages are closed, their
    /// profiles destroyed, and what the kit kept of them is dropped.
    pub async fn forget(&self, sessions: &[SessionId]) {
        self.kit.kept.forget(sessions);
        {
            let mut all = self.kit.sessions.lock().unwrap_or_else(|e| e.into_inner());
            all.retain(|s, _| !sessions.contains(s));
        }
        self.kit.private().forget(sessions);
        self.kit.surface.forget(sessions).await;
    }
}

/// The page tools over `surface`, in the specs' order.
pub fn browser_kit(surface: Arc<dyn Surface>) -> Vec<Arc<dyn Tool>> {
    BrowserKit::new(surface).tools()
}

impl PageTool {
    fn name(&self) -> &'static str {
        self.spec.name
    }

    /// Keep a page's text as the last one sent, with its frames' sites.
    fn sent(&self, session: &SessionId, view: &super::View) {
        self.kit.with(session, |s| {
            s.last.insert(view.page.clone(), view.text.clone());
            s.frames.insert(view.page.clone(), view.frame_sites.clone());
        });
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> Result<ToolDone, WebError> {
        let page = text(input, "page");
        let surface = &self.kit.surface;
        let session = &cx.session;
        let scope = vec![("scope", Value::from("pages"))];
        match self.name() {
            "page_open" => {
                let reuse = Some(page).filter(|p| !p.is_empty());
                let view = surface.open(session, text(input, "url"), reuse).await?;
                self.sent(session, &view);
                let framed = Framed {
                    lead: "",
                    view: &view,
                    show: Show::Page,
                    extra_head: String::new(),
                    body: view.text.clone(),
                    part: None,
                    parts: true,
                };
                Ok(self.frame(cx, framed, scope))
            }
            "page_read" => {
                let show = Show::named(text(input, "show")).unwrap_or(Show::Page);
                let part = from_one(input, "part")?;
                let wanted = text(input, "find");
                let (view, extra_head, body) = match show {
                    Show::Console => {
                        let console = surface.console(session, page).await?;
                        let view = surface.read(session, page).await?;
                        let (head, body) = console_view(&view.page, &console, wanted);
                        (view, head, body)
                    }
                    Show::Text => {
                        let view = surface.text(session, page).await?;
                        let body = view_body(show, &view, wanted);
                        (view, String::new(), body)
                    }
                    Show::Page | Show::Controls => {
                        let view = surface.read(session, page).await?;
                        if show == Show::Page {
                            self.sent(session, &view);
                        }
                        let body = view_body(show, &view, wanted);
                        (view, String::new(), body)
                    }
                };
                let framed = Framed {
                    lead: "",
                    view: &view,
                    show,
                    extra_head,
                    body,
                    part,
                    parts: true,
                };
                Ok(self.frame(cx, framed, scope))
            }
            "page_close" => {
                surface.close(session, page).await?;
                self.kit.with(session, |s| {
                    s.last.remove(page);
                    s.frames.remove(page);
                });
                let out = format!(
                    "Closed {}.\n{}",
                    crate::web::parts::clip(page, 8),
                    self.kit.open_pages(session)
                );
                let mut done = ToolDone::ok(out);
                done.meta = Some(Value::object([
                    ("scope", Value::from("pages")),
                    ("backend", Value::from(surface.backend())),
                    ("page", Value::from(page)),
                ]));
                Ok(done)
            }
            _ => Ok(ToolDone::error(
                "tool.unresolved",
                "The call ran without its access check.",
            )),
        }
    }
}

impl Tool for PageTool {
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
            let cap = cap(cx);
            if self.name() != "page_act" {
                let done = self.run(input, cx).await;
                return ToolOutput::Done(done.unwrap_or_else(|e| fail(e, cap)));
            }
            // The action runs on the target its access resolved, and the
            // service refuses it when the page has changed since.
            let (Some(at), Ok(a)) = (self.kit.kept.take(&cx.session, &cx.call), act_input(input))
            else {
                return unresolved();
            };
            let done = match self.kit.surface.act(&at, a.action, &a.text).await {
                Ok(acted) => self.acted(cx, &at, a.action.name(), acted),
                Err(e) => fail(e, cap),
            };
            ToolOutput::Done(done)
        })
    }
}

use harness_core::access::Access;
