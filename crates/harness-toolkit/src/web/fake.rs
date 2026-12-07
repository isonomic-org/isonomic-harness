// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit's fakes: a scripted web for [`Egress`] and canned results
//! for [`SearchProvider`]. The fake web applies the address and request
//! rules as the engine does, over names and pages a test arranges.

use super::address::{classify, parse, HostKind};
use super::{Checked, Chosen, Egress, Page, SearchHit, SearchProvider, WebError, WebResult};
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::web_errors as code;
use harness_core::AppId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

/// The public address a name the fake was told nothing about answers to.
pub const PUBLIC: &str = "93.184.215.14";
/// The most redirects a read follows.
const REDIRECTS: usize = 5;

enum Body {
    Text { title: String, text: String },
    Redirect(String),
    TooLarge,
    NotText,
}

#[derive(Default)]
struct Web {
    pages: BTreeMap<String, Body>,
    /// A name's answers, in the order its lookups get them; the last one
    /// repeats.
    names: BTreeMap<String, (Vec<String>, usize)>,
    disallowed: BTreeSet<String>,
    connections: Vec<(String, String)>,
    lookups: Vec<String>,
}

impl Web {
    /// One lookup of `host`: an address literal is itself.
    fn lookup(&mut self, host: &str) -> String {
        if classify(host) != HostKind::Name {
            return host.trim_matches(['[', ']']).to_owned();
        }
        self.lookups.push(host.to_owned());
        match self.names.get_mut(host) {
            Some((answers, used)) => {
                let i = (*used).min(answers.len().saturating_sub(1));
                *used += 1;
                answers.get(i).cloned().unwrap_or_else(|| PUBLIC.to_owned())
            }
            None => PUBLIC.to_owned(),
        }
    }

    /// The address rules: secure, and public at the address it resolves
    /// to now.
    fn check(&mut self, app: &AppId, url: &str) -> WebResult<Checked> {
        let parsed = parse(url)?;
        let blocked = || {
            WebError::new(
                code::BLOCKED_ADDRESS,
                format!(
                    "{} is a private or local address, which is never read. Use a public address.",
                    parsed.host
                ),
            )
        };
        if classify(&parsed.host) == HostKind::Blocked {
            return Err(blocked());
        }
        let pinned = self.lookup(&parsed.host);
        if classify(&pinned) != HostKind::Public {
            return Err(blocked());
        }
        Ok(Checked {
            app: app.clone(),
            url: parsed.url,
            host: parsed.host,
            pinned,
        })
    }
}

/// A scripted web. Names resolve to [`PUBLIC`] unless pointed elsewhere;
/// an address nothing was served at fails.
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

    /// Serve a page of text.
    pub fn serve(&self, url: &str, title: &str, text: &str) {
        let (title, text) = (title.to_owned(), text.to_owned());
        self.put(url, Body::Text { title, text });
    }

    /// Answer `from` with a redirect to `to`.
    pub fn redirect(&self, from: &str, to: &str) {
        self.put(from, Body::Redirect(to.to_owned()));
    }

    /// Serve a body over the download limit.
    pub fn oversized(&self, url: &str) {
        self.put(url, Body::TooLarge);
    }

    /// Serve something that is not text.
    pub fn binary(&self, url: &str) {
        self.put(url, Body::NotText);
    }

    /// The site's crawler rules disallow `url`.
    pub fn disallow(&self, url: &str) {
        let key = parse(url).map_or_else(|_| url.to_owned(), |p| p.url);
        self.web().disallowed.insert(key);
    }

    /// The answers `host`'s lookups get, in order; the last repeats.
    pub fn point(&self, host: &str, answers: &[&str]) {
        let answers = answers.iter().map(|a| (*a).to_owned()).collect();
        self.web().names.insert(host.to_owned(), (answers, 0));
    }

    /// Every name looked up, in order. An address literal is never
    /// looked up.
    pub fn lookups(&self) -> Vec<String> {
        self.web().lookups.clone()
    }

    /// Every connection made, as (host, network address), in order.
    pub fn connections(&self) -> Vec<(String, String)> {
        self.web().connections.clone()
    }
}

impl Egress for FakeEgress {
    fn check<'a>(&'a self, app: &'a AppId, url: &'a str) -> BoxFuture<'a, WebResult<Checked>> {
        ready(self.web().check(app, url))
    }

    fn read<'a>(&'a self, at: &'a Checked, chosen: Chosen) -> BoxFuture<'a, WebResult<Page>> {
        let mut web = self.web();
        let mut at = at.clone();
        let mut hops = 0;
        ready(loop {
            // Whatever a caller put in the checked address, the service
            // connects only to a public one, and only by a secure address.
            let parsed = match parse(&at.url) {
                Ok(p) if p.host == at.host && classify(&at.pinned) == HostKind::Public => p,
                Ok(_) => {
                    break Err(WebError::new(
                        code::BLOCKED_ADDRESS,
                        "That address was not checked. Read the page again.",
                    ))
                }
                Err(e) => break Err(e),
            };
            web.connections.push((at.host.clone(), at.pinned.clone()));
            if chosen == Chosen::Model && web.disallowed.contains(&parsed.url) {
                break Err(WebError::new(
                    code::DISALLOWED,
                    format!(
                        "{} asks automated readers not to read this page. Tell the person; they can ask for it by its address.",
                        at.host
                    ),
                ));
            }
            match web.pages.get(&parsed.url) {
                None => {
                    break Err(WebError::new(
                        code::FAILED,
                        format!("{} could not be read. Check the address.", parsed.url),
                    ))
                }
                Some(Body::TooLarge) => {
                    break Err(WebError::new(
                        code::TOO_LARGE,
                        "The page is over the download limit and was not read.",
                    ))
                }
                Some(Body::NotText) => {
                    break Err(WebError::new(
                        code::NOT_TEXT,
                        "What is at that address is not text and was not read.",
                    ))
                }
                Some(Body::Text { title, text }) => {
                    break Ok(Page {
                        url: parsed.url.clone(),
                        title: title.clone(),
                        text: text.clone(),
                    })
                }
                Some(Body::Redirect(to)) => {
                    hops += 1;
                    if hops > REDIRECTS {
                        break Err(WebError::new(
                            code::FAILED,
                            "The address redirected too many times and was not read.",
                        ));
                    }
                    // A redirect is checked as the first address was.
                    let to = to.clone();
                    match web.check(&at.app, &to) {
                        Ok(next) => at = next,
                        Err(e) => break Err(e),
                    }
                }
            }
        })
    }
}

/// Canned search results: a hit matches when its title or snippet holds
/// every word of the query, without case.
#[derive(Default)]
pub struct FakeSearch {
    hits: Vec<SearchHit>,
    asked: Mutex<Vec<String>>,
}

impl FakeSearch {
    /// A provider over (title, address, snippet) results.
    pub fn new(hits: &[(&str, &str, &str)]) -> Self {
        Self {
            hits: hits
                .iter()
                .map(|(title, address, snippet)| SearchHit {
                    title: (*title).to_owned(),
                    address: (*address).to_owned(),
                    snippet: (*snippet).to_owned(),
                })
                .collect(),
            asked: Mutex::default(),
        }
    }

    /// Every query asked, in order.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl SearchProvider for FakeSearch {
    fn search<'a>(
        &'a self,
        _app: &'a AppId,
        query: &'a str,
        max: usize,
    ) -> BoxFuture<'a, WebResult<Vec<SearchHit>>> {
        self.asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(query.to_owned());
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return ready(Err(WebError::new(
                code::FAILED,
                "The search needs some words to look for.",
            )));
        }
        let holds = |h: &SearchHit| {
            let text = format!("{} {}", h.title, h.snippet).to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let hits = self.hits.iter().filter(|h| holds(h)).take(max);
        ready(Ok(hits.cloned().collect()))
    }
}
