// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a test arranges on the fakes: the pages, names, answers and
//! crawler rules of [`FakeEgress`], and the canned results of
//! [`FakeSearch`].

use super::{Body, FakeEgress};
use crate::files::MemoryFs;
use crate::web::address::parse;
use crate::web::{Found, Recent, SearchHit, SearchProvider, WebError, WebResult, MAX_BODY};
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::web_errors as code;
use harness_core::AppId;
use std::sync::{Arc, Mutex};

impl FakeEgress {
    /// Serve a page of text.
    pub fn serve(&self, url: &str, title: &str, text: &str) {
        let (title, text) = (title.to_owned(), text.to_owned());
        self.put(url, Body::Text { title, text });
    }

    /// Serve an HTML document, converted by the fake's reader.
    pub fn serve_html(&self, url: &str, html: &str) {
        self.put(url, Body::Html(html.to_owned()));
    }

    /// Serve `bytes` bytes of 50-byte text lines of a content type, with
    /// or without a declared length.
    pub fn serve_raw(&self, url: &str, content_type: Option<&str>, bytes: u64, declare: bool) {
        let kind = content_type.map(str::to_owned);
        self.put(
            url,
            Body::Raw {
                kind,
                bytes,
                declare,
            },
        );
    }

    /// Answer `from` with a redirect to `to`.
    pub fn redirect(&self, from: &str, to: &str) {
        self.put(from, Body::Redirect(to.to_owned()));
    }

    /// Serve a body whose declared length is over the download limit.
    pub fn oversized(&self, url: &str) {
        self.serve_raw(url, Some("text/plain"), MAX_BODY + 1, true);
    }

    /// Serve something that is not text.
    pub fn binary(&self, url: &str) {
        self.serve_raw(url, Some("image/png"), 1000, true);
    }

    /// Answer with a status.
    pub fn status(&self, url: &str, code: u16) {
        self.put(url, Body::Status(code));
    }

    /// The answer for `host`'s crawler rules file. Without one it is 404.
    pub fn rules(&self, host: &str, code: u16, text: &str) {
        let rules = (code, text.to_owned());
        self.web().rules.insert(host.to_owned(), rules);
    }

    /// Reading `url` fails with this error, unchanged.
    pub fn fail(&self, url: &str, error: WebError) {
        self.put(url, Body::Fail(error));
    }

    /// Reading `url` times out, without waiting.
    pub fn stall(&self, url: &str) {
        self.put(url, Body::Stall);
    }

    /// The site's crawler rules disallow `url`.
    pub fn disallow(&self, url: &str) {
        let key = parse(url).map_or_else(|_| url.to_owned(), |p| p.url);
        self.web().disallowed.insert(key);
    }

    /// The answers a lookup of `host` gets; called again, it re-points
    /// the name.
    pub fn point(&self, host: &str, answers: &[&str]) {
        let answers = answers.iter().map(|a| (*a).to_owned()).collect();
        self.web().names.insert(host.to_owned(), answers);
    }

    /// Saves write through `fs`; `saves()` is true from now on.
    pub fn with_files(&self, fs: Arc<MemoryFs>) {
        self.web().files = Some(fs);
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

    /// The file service saves write through: the one given to
    /// [`with_files`](Self::with_files), else a new one in which app
    /// `chat` has the writable folder `Reports` (id `reports`).
    pub(crate) fn bench_files(&self) -> Arc<MemoryFs> {
        let mut web = self.web();
        let fs = web.files.get_or_insert_with(|| {
            let fs = MemoryFs::new();
            fs.link("chat", "reports", "Reports", false);
            Arc::new(fs)
        });
        fs.clone()
    }

    /// Body bytes handed out for the address.
    pub fn body_sent(&self, url: &str) -> u64 {
        let key = parse(url).map_or_else(|_| url.to_owned(), |p| p.url);
        self.web().sent.get(&key).copied().unwrap_or(0)
    }
}

/// Canned search results: a hit matches when its title or snippet holds
/// every word of the query, without case.
pub struct FakeSearch {
    hits: Mutex<Vec<SearchHit>>,
    applies: bool,
    calls: Mutex<Vec<(String, usize, Option<Recent>)>>,
}

impl FakeSearch {
    /// A provider over (title, address, snippet) results.
    pub fn new(hits: &[(&str, &str, &str)]) -> Self {
        let dated: Vec<_> = hits.iter().map(|(t, a, s)| (*t, *a, *s, None)).collect();
        Self::with_dates(&dated)
    }

    /// A provider over (title, address, snippet, published) results.
    pub fn with_dates(hits: &[(&str, &str, &str, Option<&str>)]) -> Self {
        let s = Self {
            hits: Mutex::default(),
            applies: true,
            calls: Mutex::default(),
        };
        s.hold(hits);
        s
    }

    /// From now on, the provider's results are these (title, address,
    /// snippet, published).
    pub fn hold(&self, hits: &[(&str, &str, &str, Option<&str>)]) {
        let hits = hits
            .iter()
            .map(|(title, address, snippet, published)| SearchHit {
                title: (*title).to_owned(),
                address: (*address).to_owned(),
                snippet: (*snippet).to_owned(),
                published: published.map(str::to_owned),
            })
            .collect();
        *self.hits.lock().unwrap_or_else(|e| e.into_inner()) = hits;
    }

    /// Whether the provider says it applied a recency value (default yes).
    pub fn applies_recent(mut self, applies: bool) -> Self {
        self.applies = applies;
        self
    }

    fn log(&self) -> std::sync::MutexGuard<'_, Vec<(String, usize, Option<Recent>)>> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every call, as (query, max, recent), in order.
    pub fn calls(&self) -> Vec<(String, usize, Option<Recent>)> {
        self.log().clone()
    }

    /// Every query asked, in order.
    pub fn asked(&self) -> Vec<String> {
        self.log().iter().map(|(q, _, _)| q.clone()).collect()
    }

    fn find(&self, query: &str, max: usize, recent: Option<Recent>) -> WebResult<Vec<SearchHit>> {
        self.log().push((query.to_owned(), max, recent));
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Err(WebError::new(
                code::FAILED,
                "The search needs some words to look for.",
            ));
        }
        let holds = |h: &SearchHit| {
            let text = format!("{} {}", h.title, h.snippet).to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        Ok(hits
            .iter()
            .filter(|h| holds(h))
            .take(max)
            .cloned()
            .collect())
    }
}

impl SearchProvider for FakeSearch {
    fn search<'a>(
        &'a self,
        _app: &'a AppId,
        query: &'a str,
        max: usize,
    ) -> BoxFuture<'a, WebResult<Vec<SearchHit>>> {
        ready(self.find(query, max, None))
    }

    fn search_recent<'a>(
        &'a self,
        _app: &'a AppId,
        query: &'a str,
        max: usize,
        recent: Option<Recent>,
    ) -> BoxFuture<'a, WebResult<Found>> {
        let found = self.find(query, max, recent).map(|hits| Found {
            hits,
            recent_applied: recent.is_some() && self.applies,
        });
        ready(found)
    }
}
