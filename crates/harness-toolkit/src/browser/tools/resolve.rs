// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The access step of the page tools: the input rules, the address and
//! site rules of `page_open`, the target of `page_act` resolved before
//! anyone is asked, and what the card shows.

use super::{PageTool, Shared};
use crate::browser::fake::wait_words;
use crate::browser::report::activity;
use crate::browser::text::Show;
use crate::browser::{Action, KEYS, MAX_TYPED};
use crate::web::address::is_web;
use crate::web::tools::{bad_input, from_one, item, screen, text, web_access, Refused};
use crate::web::WebError;
use harness_core::access::{Access, Scope};
use harness_core::kits::{browser_errors as code, web_errors};
use harness_core::{Effect, Remember, ScopeKind, SessionId, Value};
use harness_tools::ToolCtx;

/// A `page_act` call's input, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActInput {
    /// The page.
    pub page: String,
    /// The action.
    pub action: Action,
    /// The element's ref, for an action on one.
    pub element: Option<String>,
    /// The text: what to type, the option, the key, the scroll's way,
    /// the wait's words or a prompt's answer.
    pub text: String,
    /// For `wait`: the words, and whether it waits for them to go.
    pub wait: Option<(String, bool)>,
}

/// The input rules of `page_act`, in order, before the browser is asked.
pub fn act_input(input: &Value) -> Result<ActInput, WebError> {
    let page = text(input, "page");
    if page.is_empty() {
        return Err(bad_input("page_act needs `page`: a page id like p1."));
    }
    let Some(action) = Action::named(text(input, "action")) else {
        let names: Vec<&str> = Action::ALL.iter().map(|a| a.name()).collect();
        let (last, rest) = names.split_last().expect("there are actions");
        return Err(bad_input(format!(
            "action is {} or {last}.",
            rest.join(", ")
        )));
    };
    let raw = input.get("text").and_then(Value::as_str).unwrap_or("");
    let element = Some(text(input, "ref"))
        .filter(|r| !r.is_empty() && action.on_element())
        .map(str::to_owned);
    if action.needs_ref() && element.is_none() {
        return Err(bad_input(format!(
            "{} needs ref: an element like e3 from the page's latest text.",
            action.name()
        )));
    }
    let well_formed = |r: &str| {
        r.strip_prefix('e')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    if element.as_deref().is_some_and(|r| !well_formed(r)) {
        return Err(WebError::new(
            code::STALE_REF,
            "The page changed. Read it again with page_read.",
        ));
    }
    if raw.len() > MAX_TYPED {
        return Err(bad_input(
            "The text is over 10,000 bytes. Type less at a time.",
        ));
    }
    let mut out = ActInput {
        page: page.to_owned(),
        action,
        element,
        text: raw.to_owned(),
        wait: None,
    };
    match action {
        Action::Select if raw.trim().is_empty() => {
            return Err(bad_input("select needs text: the option's label."))
        }
        Action::Press if !KEYS.contains(&raw) => {
            return Err(bad_input(format!(
                "press takes one key: {}.",
                KEYS.join(", ")
            )))
        }
        Action::Scroll if !["", "up", "down"].contains(&raw.trim()) => {
            return Err(bad_input("scroll takes text up or down."))
        }
        Action::Scroll => out.text = raw.trim().to_owned(),
        Action::Wait => out.wait = Some(wait_words(raw)),
        _ => {}
    }
    Ok(out)
}

/// The page a `page_read` or `page_close` call names.
fn page_of<'a>(tool: &str, input: &'a Value) -> Result<&'a str, WebError> {
    match text(input, "page") {
        "" => Err(bad_input(format!(
            "{tool} needs `page`: a page id like p1."
        ))),
        p => Ok(p),
    }
}

impl Shared {
    /// The site a page is on, by the browser's list.
    pub(super) fn site_of(&self, session: &SessionId, page: &str) -> String {
        let pages = self.surface.pages(session);
        let found = pages.into_iter().find(|p| p.page == page);
        found.map(|p| p.site).unwrap_or_default()
    }

    /// `reads_private_data` when any of `sites` is signed in; the call's
    /// result then teaches the private values.
    fn adds(&self, cx: &ToolCtx, sites: &[&str]) -> Vec<Effect> {
        let signed = self.with(&cx.session, |s| sites.iter().any(|x| s.signed.contains(*x)));
        match signed {
            true => {
                self.private().reads_private(&cx.session, &cx.call);
                vec![Effect::ReadsPrivateData]
            }
            false => Vec::new(),
        }
    }

    fn keep_line(&self, cx: &ToolCtx, line: String) {
        self.with(&cx.session, |s| {
            s.lines.push_back((cx.call.clone(), line));
            while s.lines.len() > 16 {
                s.lines.pop_front();
            }
        });
    }
}

impl PageTool {
    pub(super) async fn resolve(&self, input: &Value, cx: &ToolCtx) -> Result<Access, WebError> {
        let kit = &self.kit;
        let session = &cx.session;
        match self.name() {
            "page_open" => {
                let url = text(input, "url");
                if url.is_empty() {
                    return Err(bad_input(
                        "page_open needs `url`: a full address starting with https://.",
                    ));
                }
                if !is_web(url) {
                    return Err(bad_input("Only web addresses (https) can be opened."));
                }
                let sites = kit.with(session, |s| s.sites.clone());
                let private = kit.private();
                let parsed = private.with(session, |p| screen(url, &sites, p));
                let parsed = parsed.map_err(refused)?;
                let site = crate::web::address::last_two_labels(&parsed.host);
                let mut preview = vec![item("Address", parsed.url)];
                if let Some(Value::String(page)) = input.get("page") {
                    preview.push(item("In page", page.trim()));
                }
                let mut access = web_access("pages", preview);
                access.adds = kit.adds(cx, &[&site]);
                kit.keep_line(cx, activity("page_open", None, "", &site));
                Ok(access)
            }
            "page_act" => {
                let a = act_input(input)?;
                let target = kit
                    .surface
                    .target(session, &a.page, a.element.as_deref(), a.action);
                let target = target.await?;
                let shown_site = match &target.within {
                    Some(outer) => format!("{} (inside {outer})", target.site),
                    None => target.site.clone(),
                };
                let mut preview = vec![item("Site", shown_site)];
                match (&target.dialog, a.action.answers()) {
                    (Some(d), true) => {
                        preview.push(item("Dialog", format!("{}: {}", d.kind.name(), d.text)));
                        let answer = if a.action == Action::Accept {
                            "Accept"
                        } else {
                            "Dismiss"
                        };
                        preview.push(item("Answer", answer));
                    }
                    _ => {
                        preview.push(item("Action", a.action.name()));
                        preview.push(item("On", target.label.as_str()));
                    }
                }
                if !a.text.is_empty() {
                    preview.push(item("Text", a.text.as_str()));
                }
                let mut sites = vec![target.site.as_str()];
                sites.extend(target.within.as_deref());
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
                    adds: kit.adds(cx, &sites),
                };
                let line = activity("page_act", Some(a.action), &target.label, &target.site);
                kit.keep_line(cx, line);
                kit.kept.put(session, &cx.call, target);
                Ok(access)
            }
            tool => {
                let page = page_of(tool, input)?;
                let mut label = "";
                if tool == "page_read" {
                    let show = Show::named(text(input, "show")).map_err(bad_input)?;
                    if show == Show::Console {
                        label = "console";
                    }
                    from_one(input, "part")?;
                }
                let site = kit.site_of(session, page);
                let mut sites = vec![site.clone()];
                if tool == "page_read" {
                    sites.extend(
                        kit.with(session, |s| s.frames.get(page).cloned().unwrap_or_default()),
                    );
                }
                let names: Vec<&str> = sites.iter().map(String::as_str).collect();
                let mut access = web_access("pages", vec![item("Page", page)]);
                if tool == "page_read" {
                    access.adds = kit.adds(cx, &names);
                }
                kit.keep_line(cx, activity(tool, None, label, &site));
                Ok(access)
            }
        }
    }
}

/// The browser's sentences for an address the rules refuse.
fn refused(r: Refused) -> WebError {
    match r {
        Refused::Parse(e) if e.code == web_errors::INSECURE => {
            bad_input("Only web addresses (https) can be opened.")
        }
        Refused::Parse(e) if e.code == "tool.input" => e,
        Refused::Parse(e) => WebError::new(code::BLOCKED_ADDRESS, e.message),
        Refused::Blocked(_) => WebError::new(
            code::BLOCKED_ADDRESS,
            "Private and local addresses are never opened. Use a public address.",
        ),
        Refused::Site(host) => WebError::new(
            code::SITE_BLOCKED,
            format!("{host} is not allowed here. Use another site."),
        ),
        Refused::Secret => WebError::new(
            web_errors::SECRET_IN_ADDRESS,
            "The address carries what looks like a key or token. Secrets are not sent in addresses.",
        ),
    }
}
