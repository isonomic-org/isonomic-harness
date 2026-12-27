// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The four page tools over a [`Surface`]. Opening, reading and closing
//! act on the web; `page_act` acts on the site its page is on when the
//! call is made, and `access` resolves that site and the element before
//! the person is asked. Every result ends with the session's open pages
//! and fits the session's cap.

use super::{Action, Surface, Target, View, MAX_PAGES};
use crate::web::address::{classify, parse, HostKind};
use crate::web::parts::{clip, pick};
use crate::web::tools::{bad_input, cap, fail, from_one, item, room, text, unresolved, web_access};
use crate::web::{Kept, WebError};
use harness_core::access::{Access, Scope};
use harness_core::kits::{browser_errors as code, kit_spec, KitSpec, BROWSER_SPECS};
use harness_core::offer::KitMember;
use harness_core::{future::BoxFuture, Remember, ScopeKind, SessionId, Value};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The most a result around a page's text can take, in bytes: the lead
/// line, the page's id, title and address, the words a part line gains
/// when another tool shows it, and the open pages. The part line itself
/// fits in the 64 bytes `room` keeps back.
const FRAME: usize = LEAD + HEAD + "page_read, ".len() + FOOT;
const LEAD: usize = 200 + 1;
const HEAD: usize = "Page : \n\n".len() + 8 + 80 + 240;
const FOOT: usize = "Open pages: .\n".len() + MAX_PAGES * (8 + 40 + 40 + "  (); ".len()) + 32;

/// One page tool.
pub struct PageTool {
    spec: &'static KitSpec,
    surface: Arc<dyn Surface>,
    kept: Arc<Kept<Target>>,
}

/// The browser kit: its tools, and what each open call resolved.
pub struct BrowserKit {
    surface: Arc<dyn Surface>,
    kept: Arc<Kept<Target>>,
}

impl BrowserKit {
    /// The kit over a surface.
    pub fn new(surface: Arc<dyn Surface>) -> Self {
        let kept = Arc::new(Kept::default());
        Self { surface, kept }
    }

    /// The four page tools, in the specs' order.
    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        BROWSER_SPECS
            .iter()
            .filter_map(|s| kit_spec(s.name))
            .map(|spec| {
                Arc::new(PageTool {
                    spec,
                    surface: self.surface.clone(),
                    kept: self.kept.clone(),
                }) as Arc<dyn Tool>
            })
            .collect()
    }

    /// These sessions were purged: their pages are closed, their
    /// profiles destroyed, and what their calls resolved is dropped.
    pub async fn forget(&self, sessions: &[SessionId]) {
        self.kept.forget(sessions);
        self.surface.forget(sessions).await;
    }
}

/// The page tools over `surface`, in the specs' order.
pub fn browser_kit(surface: Arc<dyn Surface>) -> Vec<Arc<dyn Tool>> {
    BrowserKit::new(surface).tools()
}

fn input_error(message: &str) -> ToolDone {
    ToolDone::error("tool.input", message)
}

/// The page id a call names.
fn page_of(input: &Value) -> Result<&str, WebError> {
    match text(input, "page") {
        "" => Err(bad_input("Name the page with `page`, like p1.")),
        p => Ok(p),
    }
}

/// The action a `page_act` call names, and its text.
fn action_of(input: &Value) -> Result<(Action, &str), WebError> {
    let Some(action) = Action::named(text(input, "action")) else {
        return Err(bad_input(
            "action is click, type, select, submit, back or scroll.",
        ));
    };
    let typed = input.get("text").and_then(Value::as_str).unwrap_or("");
    if action.on_element() && text(input, "ref").is_empty() {
        let msg = format!(
            "{} needs `ref`, like e3, from the page's text.",
            action.name()
        );
        return Err(bad_input(msg));
    }
    if action.takes_text() && typed.is_empty() {
        let msg = format!("{} needs `text`.", action.name());
        return Err(bad_input(msg));
    }
    if action == Action::Scroll && !["", "up", "down"].contains(&typed) {
        return Err(bad_input("To scroll, text is up or down."));
    }
    Ok((action, typed))
}

impl PageTool {
    fn name(&self) -> &'static str {
        self.spec.name
    }

    async fn resolve(&self, input: &Value, cx: &ToolCtx) -> Result<Access, WebError> {
        match self.name() {
            "page_open" => {
                let url = text(input, "url");
                if url.is_empty() {
                    return Err(bad_input(
                        "page_open needs `url`: a full address starting with https://.",
                    ));
                }
                let blocked = |why: &str| WebError::new(code::BLOCKED_ADDRESS, why);
                let parsed = parse(url).map_err(|_| {
                    blocked("Only full, secure addresses are opened: the address must start with https://.")
                })?;
                if classify(&parsed.host) == HostKind::Blocked {
                    return Err(blocked(
                        "Private and local addresses are never opened. Use a public address.",
                    ));
                }
                let mut preview = vec![item("Address", parsed.url)];
                if let Some(Value::String(page)) = input.get("page") {
                    preview.push(item("In page", page.trim()));
                }
                Ok(web_access("pages", preview))
            }
            "page_act" => {
                let page = page_of(input)?;
                let (action, typed) = action_of(input)?;
                let element = Some(text(input, "ref")).filter(|r| !r.is_empty());
                let element = element.filter(|_| action.on_element());
                let target = self.surface.target(&cx.session, page, element, action);
                let target = target.await?;
                let mut preview = vec![
                    item("Site", target.site.as_str()),
                    item("Action", action.name()),
                    item("On", target.label.as_str()),
                ];
                if !typed.is_empty() {
                    preview.push(item("Text", typed));
                }
                let access = Access {
                    sensitive: false,
                    scope: Scope {
                        kind: ScopeKind::Site,
                        id: target.site.clone(),
                        label: target.site.clone(),
                    },
                    preview,
                    reversible: false,
                    remember: Remember::Session,
                    confined: false,
                    effects: None,
                    also: Vec::new(),
                    adds: Vec::new(),
                };
                self.kept.put(&cx.session, &cx.call, target);
                Ok(access)
            }
            _ => {
                let page = page_of(input)?;
                from_one(input, "part")?;
                Ok(web_access("pages", vec![item("Page", page)]))
            }
        }
    }

    /// The session's open pages, as every result's last line. The line
    /// has a fixed most length: it names at most [`MAX_PAGES`] pages and
    /// counts the rest, whatever the surface lists.
    fn open_pages(&self, cx: &ToolCtx) -> String {
        let pages = self.surface.pages(&cx.session);
        if pages.is_empty() {
            return "Open pages: none.\n".into();
        }
        let more = match pages.len().saturating_sub(MAX_PAGES) {
            0 => None,
            n => Some(format!("and {n} more")),
        };
        let listed: Vec<String> = pages
            .iter()
            .take(MAX_PAGES)
            .map(|p| {
                let (title, site) = (clip(p.title.trim(), 40), clip(&p.site, 40));
                format!("{} {title} ({site})", clip(&p.page, 8))
            })
            .chain(more)
            .collect();
        format!("Open pages: {}.\n", listed.join("; "))
    }

    /// A page as a result: what changed, the page's id, title and
    /// address, its text (narrowed to `find`, in parts), the open pages.
    fn show(&self, input: &Value, cx: &ToolCtx, lead: &str, view: &View, scope: &str) -> ToolDone {
        let cap = cap(cx);
        let lead = match lead {
            "" => String::new(),
            l => format!("{}\n", clip(l, 200)),
        };
        let head = format!(
            "{lead}Page {}: {}\n{}\n",
            clip(&view.page, 8),
            clip(view.title.trim(), 80),
            clip(&view.address, 240)
        );
        let foot = self.open_pages(cx);
        let find = text(input, "find");
        let narrowed: String;
        let body = if self.name() == "page_read" && !find.is_empty() {
            let wanted = find.to_lowercase();
            let lines = view.text.lines();
            let kept: Vec<&str> = lines
                .filter(|l| l.to_lowercase().contains(&wanted))
                .collect();
            narrowed = match kept.is_empty() {
                true => format!("Nothing on the page contains \"{}\".\n", clip(find, 80)),
                false => kept.join("\n") + "\n",
            };
            narrowed.as_str()
        } else if view.text.is_empty() {
            "The page has nothing to show.\n"
        } else {
            view.text.as_str()
        };
        let wanted = match self.name() {
            "page_read" => from_one(input, "part").unwrap_or(None),
            _ => None,
        };
        // The same budget for every tool, so a page shown in parts by an
        // action is read on by page_read from where the action left off.
        let budget = room(cap, FRAME);
        let part = match pick(body, budget, wanted) {
            Ok(p) => p,
            Err(1) => return input_error("The page has one part; leave part out."),
            Err(n) => return input_error(&format!("The page has {n} parts; part is 1 to {n}.")),
        };
        // A page shown in parts by another tool is read on with page_read.
        let line = match self.name() {
            "page_read" => part.line.clone(),
            _ => part.line.replace("Go on with", "Go on with page_read,"),
        };
        let out = format!("{head}{line}{}{foot}", part.text);
        let mut done = ToolDone::ok(clip(&out, cap));
        done.meta = Some(Value::object([
            ("scope", Value::from(scope)),
            ("backend", Value::from(self.surface.backend())),
            ("page", Value::from(view.page.as_str())),
            ("address", Value::from(view.address.as_str())),
        ]));
        done
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> Result<ToolDone, WebError> {
        let page = text(input, "page");
        match self.name() {
            "page_open" => {
                let reuse = Some(page).filter(|p| !p.is_empty());
                let url = text(input, "url");
                let view = self.surface.open(&cx.session, url, reuse).await?;
                Ok(self.show(input, cx, "", &view, "pages"))
            }
            "page_read" => {
                let view = self.surface.read(&cx.session, page).await?;
                Ok(self.show(input, cx, "", &view, "pages"))
            }
            "page_close" => {
                self.surface.close(&cx.session, page).await?;
                let out = format!("Closed {}.\n{}", clip(page, 8), self.open_pages(cx));
                let mut done = ToolDone::ok(out);
                done.meta = Some(Value::object([
                    ("scope", Value::from("pages")),
                    ("backend", Value::from(self.surface.backend())),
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
            let (Some(at), Ok((action, typed))) =
                (self.kept.take(&cx.session, &cx.call), action_of(input))
            else {
                return unresolved();
            };
            let done = match self.surface.act(&at, action, typed).await {
                Ok(acted) => self.show(input, cx, &acted.changed, &acted.view, &at.site),
                Err(e) => fail(e, cap),
            };
            ToolOutput::Done(done)
        })
    }
}
