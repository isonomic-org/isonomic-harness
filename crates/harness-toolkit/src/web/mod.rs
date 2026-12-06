// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit (`docs/kits-web.md`): `read_url` over [`Egress`] and
//! `web_search` over a [`SearchProvider`]. The engine implements both
//! services; [`FakeEgress`] and [`FakeSearch`] are the fakes, and
//! [`contract`] holds the suites every implementation passes.

pub mod address;
pub mod contract;
mod fake;
mod kept;
pub mod parts;
pub(crate) mod tools;

pub use fake::{FakeEgress, FakeSearch, PUBLIC};
pub(crate) use kept::Kept;
pub use tools::{web_grants, WebKit, WebTool, DEFAULT_CAP, MAX_RESULTS, MIN_CAP};

use harness_core::future::BoxFuture;
use harness_core::AppId;

/// A web or browser service failure, with one of the kits' error codes
/// ([`harness_core::kits::web_errors`], [`harness_core::kits::browser_errors`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebError {
    /// The error code.
    pub code: &'static str,
    /// What the model reads: one sentence that says what to do next.
    pub message: String,
}

impl WebError {
    /// An error with a code and a message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The result of a web service call.
pub type WebResult<T> = Result<T, WebError>;

/// An address that passed the address rules, with the network address it
/// was checked against. A read connects to `pinned` and never looks the
/// name up again, so a name cannot be pointed elsewhere after the check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The app the check was made for.
    pub app: AppId,
    /// The address to fetch, as [`address::parse`] gives it.
    pub url: String,
    /// Its host.
    pub host: String,
    /// The network address the host was checked against, as the service
    /// writes it. Opaque to the tools.
    pub pinned: String,
}

/// Who chose the address of a read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chosen {
    /// The model: the site's crawler rules are obeyed.
    Model,
    /// The person, who wrote the address in a message: their own request,
    /// fetched without the crawler-rules check.
    Person,
}

/// A page as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// The final address, after redirects.
    pub url: String,
    /// Its title; may be empty.
    pub title: String,
    /// Its readable text, whole. No script ran to make it.
    pub text: String,
}

/// Reaching the web for `read_url`. Everything it returns is untrusted
/// content.
///
/// **Address rules.** Secure addresses only. Private, loopback and
/// link-local addresses are refused, and the connection goes to the
/// address that was checked. Every redirect is checked the same way.
///
/// **Request rules.** Read requests only, with no cookies and no
/// credentials; at most five redirects; download size and time are
/// capped; a site's crawler rules are obeyed unless the person chose the
/// address.
pub trait Egress: Send + Sync {
    /// Check `url` under the address rules for `app`, and pin the network
    /// address it will be fetched from.
    fn check<'a>(&'a self, app: &'a AppId, url: &'a str) -> BoxFuture<'a, WebResult<Checked>>;

    /// Fetch a checked address under the request rules and give its
    /// readable text.
    fn read<'a>(&'a self, at: &'a Checked, chosen: Chosen) -> BoxFuture<'a, WebResult<Page>>;

    /// Which backend serves it, for the result's meta.
    fn backend(&self) -> &'static str {
        "host"
    }
}

/// One search result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    /// The page's title.
    pub title: String,
    /// Its address.
    pub address: String,
    /// A short extract.
    pub snippet: String,
}

/// A web search service. A host without one registers no `web_search`.
/// Everything it returns is untrusted content.
pub trait SearchProvider: Send + Sync {
    /// The best results for `query`, best first, never more than `max`.
    fn search<'a>(
        &'a self,
        app: &'a AppId,
        query: &'a str,
        max: usize,
    ) -> BoxFuture<'a, WebResult<Vec<SearchHit>>>;
}
