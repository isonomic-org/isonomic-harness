// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit's fakes: a scripted web for [`Egress`] and canned results
//! for [`SearchProvider`]. The fake web applies the address, site, fetch,
//! redirect, crawler and save rules of `docs/kits-web.md` as a real
//! service does, over names and pages a test arranges (knobs in
//! [`knobs`]). It keeps no time: a stall is scripted.

mod html;
mod knobs;

pub use knobs::FakeSearch;

use super::address::{classify, last_two_labels, parse, HostKind};
use super::text::{content_kind, ContentKind, NO_TYPE};
use super::{
    Checked, Chosen, Egress, Follow, Page, ReadHow, Saved, SiteRules, WebError, WebResult,
    MAX_BODY, MAX_REDIRECTS, MAX_SAVE, MAX_TEXT,
};
use crate::files::{MemoryFs, Place};
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::web_errors as code;
use harness_core::AppId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// The public address a name the fake was told nothing about answers to.
pub const PUBLIC: &str = "93.184.215.14";
/// The most answers of a lookup the check looks at.
const ANSWERS: usize = 8;

enum Body {
    Text {
        title: String,
        text: String,
    },
    Html(String),
    Raw {
        kind: Option<String>,
        bytes: u64,
        declare: bool,
    },
    Redirect(String),
    Status(u16),
    Fail(WebError),
    Stall,
}

#[derive(Default)]
struct Web {
    pages: BTreeMap<String, Body>,
    /// A name's answers, as one lookup gets them.
    names: BTreeMap<String, Vec<String>>,
    disallowed: BTreeSet<String>,
    rules: BTreeMap<String, (u16, String)>,
    connections: Vec<(String, String)>,
    lookups: Vec<String>,
    sent: BTreeMap<String, u64>,
    /// Hosts checked public once.
    public: BTreeSet<String>,
    /// Hosts that answered privately after that, refused for good.
    changed: BTreeSet<String>,
    files: Option<Arc<MemoryFs>>,
}

fn blocked(host: &str) -> WebError {
    WebError::new(
        code::BLOCKED_ADDRESS,
        format!("{host} is a private or local address, which is never read. Use a public address."),
    )
}

fn failed(message: String) -> WebError {
    WebError::new(code::FAILED, message)
}

/// `lines` of 50-byte text lines, `bytes` long.
fn lines(bytes: u64) -> String {
    let line = format!("{}\n", "x".repeat(49));
    let mut text = line.repeat((bytes / 50) as usize);
    text.push_str(&"x".repeat((bytes % 50) as usize));
    text
}

/// `text` cut after a line at the readable-text limit.
fn kept(mut text: String) -> (String, bool) {
    if text.len() <= MAX_TEXT {
        return (text, false);
    }
    let at = text[..MAX_TEXT].rfind('\n').map_or(0, |i| i + 1);
    text.truncate(at);
    (text, true)
}

/// Whether a crawler-rules file lets `path` be read: the `*` group,
/// longest match wins, allow wins a tie.
fn rules_allow(text: &str, path: &str) -> bool {
    let (mut on, mut best) = (false, (0usize, true));
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        match k.as_str() {
            "user-agent" => on = v == "*",
            "allow" | "disallow" if on && !v.is_empty() && path.starts_with(v) => {
                let allow = k == "allow";
                if v.len() > best.0 || (v.len() == best.0 && allow) {
                    best = (v.len(), allow);
                }
            }
            _ => {}
        }
    }
    best.1
}

/// The path and query of a normal address.
fn path_of(url: &str) -> &str {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    rest.find('/').map_or("/", |i| &rest[i..])
}

/// Resolve a redirect target against the current address.
fn target(current: &str, to: &str) -> String {
    match to.starts_with('/') && !to.starts_with("//") {
        true => {
            let rest = current.strip_prefix("https://").unwrap_or(current);
            let host = rest.split('/').next().unwrap_or(rest);
            format!("https://{host}{to}")
        }
        false => to.to_owned(),
    }
}

impl Web {
    /// One lookup of `host`: an address literal is itself.
    fn lookup(&mut self, host: &str) -> Vec<String> {
        if classify(host) != HostKind::Name {
            return vec![host.trim_matches(['[', ']']).to_owned()];
        }
        self.lookups.push(host.to_owned());
        self.names
            .get(host)
            .cloned()
            .unwrap_or_else(|| vec![PUBLIC.to_owned()])
    }

    /// The address rules: secure, and public at every answer it resolves
    /// to now; a host that turned private is refused for good.
    fn check(&mut self, app: &AppId, url: &str) -> WebResult<Checked> {
        let parsed = parse(url)?;
        if classify(&parsed.host) == HostKind::Blocked {
            return Err(blocked(&parsed.host));
        }
        let changed = || {
            WebError::new(
                code::BLOCKED_ADDRESS,
                format!(
                    "{} changed to a private or local address and is no longer read.",
                    parsed.host
                ),
            )
        };
        if self.changed.contains(&parsed.host) {
            return Err(changed());
        }
        let answers = self.lookup(&parsed.host);
        let Some(pinned) = answers.first().cloned() else {
            return Err(failed(format!("Could not find {}.", parsed.host)));
        };
        let private = answers
            .iter()
            .take(ANSWERS)
            .any(|a| classify(a) != HostKind::Public);
        if private {
            if self.public.contains(&parsed.host) {
                self.changed.insert(parsed.host.clone());
                return Err(changed());
            }
            return Err(blocked(&parsed.host));
        }
        self.public.insert(parsed.host.clone());
        Ok(Checked {
            app: app.clone(),
            url: parsed.url,
            host: parsed.host,
            pinned,
        })
    }

    /// Whether the crawler rules of `at`'s host let it be read.
    fn crawl(&self, at: &Checked) -> WebResult<()> {
        let refused = |second: bool| {
            let m = match second {
                false => format!("{} does not allow automated reading of this address. The person can ask for it themselves.", at.host),
                true => format!("{}'s crawler rules could not be read, so the address is not read. The person can ask for it themselves.", at.host),
            };
            Err(WebError::new(code::DISALLOWED, m))
        };
        if self.disallowed.contains(&at.url) {
            return refused(false);
        }
        match self.rules.get(&at.host) {
            None => Ok(()),
            Some((401 | 403, _)) => refused(true),
            Some((c, _)) if *c >= 500 => refused(true),
            Some((c, _)) if *c >= 400 => Ok(()),
            Some((_, text)) if rules_allow(text, path_of(&at.url)) => Ok(()),
            Some(_) => refused(false),
        }
    }

    /// Follow `at` to the first answer that is not a redirect, under the
    /// redirect, site and crawler rules. Gives the final address and the
    /// hop count; `tool` names the tool in the redirect sentence.
    fn follow(&mut self, at: &Checked, how: ReadHow<'_>, tool: &str) -> WebResult<(Checked, u8)> {
        let (first, mut at, mut hops) = (at.url.clone(), at.clone(), 0u8);
        let mut seen = BTreeSet::from([at.url.clone()]);
        loop {
            // Whatever a caller put in the checked address, the service
            // connects only to a public one, and only by a secure address.
            match parse(&at.url) {
                Ok(p) if p.host == at.host && classify(&at.pinned) == HostKind::Public => {}
                Ok(_) => {
                    return Err(WebError::new(
                        code::BLOCKED_ADDRESS,
                        "That address was not checked. Read the page again.",
                    ))
                }
                Err(e) => return Err(e),
            }
            self.connections.push((at.host.clone(), at.pinned.clone()));
            if how.chosen == Chosen::Model {
                self.crawl(&at)?;
            }
            let Some(Body::Redirect(to)) = self.pages.get(&at.url) else {
                return Ok((at, hops));
            };
            let to = target(&at.url, to);
            hops += 1;
            if hops > MAX_REDIRECTS {
                return Err(failed(format!("{first} redirected more than 5 times.")));
            }
            let next = parse(&to)?;
            if !seen.insert(next.url.clone()) {
                return Err(failed(format!("{first} redirects in a loop.")));
            }
            if classify(&next.host) == HostKind::Blocked {
                return Err(blocked(&next.host));
            }
            if how.sites.refuses(&next.host) {
                return Err(site_blocked(&next.host));
            }
            if how.follow == Follow::SameSite
                && last_two_labels(&next.host) != last_two_labels(&at.host)
            {
                return Err(WebError::new(
                    code::REDIRECTED,
                    format!(
                        "{} redirects to {}. Call {tool} with that address.",
                        at.host, next.url
                    ),
                ));
            }
            at = self.check(&at.app, &next.url)?;
        }
    }

    fn body(&mut self, at: &Checked) -> WebResult<Page> {
        let url = at.url.clone();
        let page = |title: &str, text: String| {
            let (text, cut) = kept(text);
            Page {
                cut,
                ..Page::new(url.clone(), title, text)
            }
        };
        let answer = match self.pages.get(&url) {
            None => Err(failed(format!("{} answered 404.", at.host))),
            Some(Body::Status(204)) => Ok(Page::new(url.clone(), "", "")),
            Some(Body::Status(c)) => Err(failed(format!("{} answered {c}.", at.host))),
            Some(Body::Fail(e)) => Err(e.clone()),
            Some(Body::Stall) => Err(failed(format!("{} timed out after 30 s.", at.host))),
            Some(Body::Redirect(_)) => Err(failed(format!("{url} redirects in a loop."))),
            Some(Body::Text { title, text }) => Ok(page(title, text.clone())),
            Some(Body::Html(h)) => {
                let read = html::read(h, &url);
                let mut p = page(&read.title, read.text);
                p.cut |= read.cut;
                p.needs_scripts = read.needs_scripts;
                Ok(p)
            }
            Some(Body::Raw {
                kind,
                bytes,
                declare,
            }) => {
                let (bytes, declare) = (*bytes, *declare);
                match kind.as_deref().map_or(ContentKind::NotText, content_kind) {
                    _ if declare && bytes > MAX_BODY => Err(WebError::new(
                        code::TOO_LARGE,
                        format!("{url} is over 5 MiB."),
                    )),
                    ContentKind::NotText => Err(not_text(&url, kind.as_deref())),
                    _ => {
                        let mut p = page("", lines(bytes.min(MAX_BODY)));
                        p.cut |= bytes > MAX_BODY;
                        Ok(p)
                    }
                }
            }
        };
        if let Ok(p) = &answer {
            *self.sent.entry(url).or_insert(0) += p.text.len() as u64;
        }
        answer
    }

    fn save(
        &mut self,
        at: &Checked,
        chosen: Chosen,
        sites: &SiteRules,
        to: &Place,
    ) -> WebResult<Saved> {
        let how = ReadHow {
            chosen,
            follow: Follow::SameSite,
            sites,
        };
        let (at, _) = self.follow(at, how, "save_url")?;
        let Some(fs) = self.files.clone() else {
            return Err(failed("Saving files is not available here.".into()));
        };
        let (kind, bytes) = match self.pages.get(&at.url) {
            Some(Body::Raw {
                kind,
                bytes,
                declare,
            }) => {
                if *bytes > MAX_SAVE {
                    let sent = if *declare { 0 } else { MAX_SAVE };
                    *self.sent.entry(at.url.clone()).or_insert(0) += sent;
                    return Err(WebError::new(
                        code::TOO_LARGE,
                        format!("{} is over 50 MiB. It was not saved.", at.url),
                    ));
                }
                (kind.clone(), *bytes)
            }
            Some(Body::Text { text, .. }) => (Some("text/plain".into()), text.len() as u64),
            Some(Body::Html(h)) => (Some("text/html".into()), h.len() as u64),
            _ => {
                self.body(&at)?;
                return Err(failed(format!("{} answered 404.", at.host)));
            }
        };
        if fs.size(&to.folder, &to.path).is_some() {
            return Err(WebError::new(
                harness_core::kits::files_errors::EXISTS,
                format!(
                    "{}/{} exists already. Give a new file name.",
                    to.label, to.path
                ),
            ));
        }
        fs.put_hollow(&to.folder, &to.path, bytes);
        *self.sent.entry(at.url.clone()).or_insert(0) += bytes;
        let content_type = kind
            .map(|k| {
                k.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
            })
            .filter(|k| !k.is_empty())
            .unwrap_or_else(|| "application/octet-stream".into());
        Ok(Saved {
            url: at.url,
            bytes,
            content_type,
        })
    }
}

fn site_blocked(host: &str) -> WebError {
    WebError::new(
        code::SITE_BLOCKED,
        format!("{host} is not allowed here. Use another site."),
    )
}

fn not_text(url: &str, kind: Option<&str>) -> WebError {
    let message = match kind.map(str::trim).filter(|k| !k.is_empty()) {
        None => format!("{url} {NO_TYPE}"),
        Some(k) => format!(
            "{url} is {}, not text.",
            k.split(';').next().unwrap_or(k).trim()
        ),
    };
    WebError::new(code::NOT_TEXT, message)
}

/// A scripted web. Names resolve to [`PUBLIC`] unless pointed elsewhere;
/// an address nothing was served at answers 404.
#[derive(Default)]
pub struct FakeEgress {
    web: Mutex<Web>,
}

impl FakeEgress {
    /// An empty web.
    pub fn new() -> Self {
        Self::default()
    }

    fn web(&self) -> std::sync::MutexGuard<'_, Web> {
        self.web.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn put(&self, url: &str, body: Body) {
        let key = parse(url).map_or_else(|_| url.to_owned(), |p| p.url);
        self.web().pages.insert(key, body);
    }

    fn run(&self, at: &Checked, how: ReadHow<'_>) -> WebResult<Page> {
        let mut web = self.web();
        let (end, hops) = web.follow(at, how, "read_url")?;
        let mut page = web.body(&end)?;
        page.redirects = hops;
        Ok(page)
    }
}

impl Egress for FakeEgress {
    fn check<'a>(&'a self, app: &'a AppId, url: &'a str) -> BoxFuture<'a, WebResult<Checked>> {
        ready(self.web().check(app, url))
    }

    fn read<'a>(&'a self, at: &'a Checked, chosen: Chosen) -> BoxFuture<'a, WebResult<Page>> {
        let sites = SiteRules::default();
        let how = ReadHow {
            chosen,
            follow: Follow::Any,
            sites: &sites,
        };
        ready(self.run(at, how))
    }

    fn read_with<'a>(
        &'a self,
        at: &'a Checked,
        how: ReadHow<'a>,
    ) -> BoxFuture<'a, WebResult<Page>> {
        ready(self.run(at, how))
    }

    fn save<'a>(
        &'a self,
        at: &'a Checked,
        chosen: Chosen,
        sites: &'a SiteRules,
        to: &'a Place,
    ) -> BoxFuture<'a, WebResult<Saved>> {
        ready(self.web().save(at, chosen, sites, to))
    }

    fn saves(&self) -> bool {
        self.web().files.is_some()
    }
}
