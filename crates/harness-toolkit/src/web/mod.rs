// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit (`docs/kits-web.md`): `read_url` over [`Egress`],
//! `web_search` over a [`SearchProvider`] and `save_url` into a linked
//! folder. The engine implements both services; [`FakeEgress`] and
//! [`FakeSearch`] are the fakes, and [`contract`] holds the suites every
//! implementation passes.

pub mod address;
pub mod cache;
pub mod contract;
mod fake;
mod kept;
pub mod limit;
pub mod parts;
pub mod private;
pub mod secret;
pub mod sites;
pub mod text;
pub(crate) mod tools;

pub use fake::{FakeEgress, FakeSearch, PUBLIC};
pub(crate) use kept::Kept;
pub use private::PrivateStore;
pub use sites::SiteRules;
pub use tools::{web_grants, WebKit, WebOpen, WebTool, MAX_QUERY, MAX_RESULTS};

use harness_core::future::BoxFuture;
use harness_core::kits::web_errors;
use harness_core::AppId;

/// The result cap of the web and browser kits when the offer gives none,
/// and the most either uses whatever the offer gives.
pub const DEFAULT_CAP: usize = 4096;
/// The smallest cap the tools work to; a smaller one is raised to it.
pub const MIN_CAP: usize = 1024;
/// The longest address, in bytes.
pub const MAX_ADDRESS: usize = 2048;
/// The most body bytes a read keeps, after decoding.
pub const MAX_BODY: u64 = 5 * 1024 * 1024;
/// The most readable text a page gives, in bytes.
pub const MAX_TEXT: usize = 256 * 1024;
/// The whole time of one read, in milliseconds.
pub const READ_MS: u64 = 30_000;
/// The most redirects one read follows.
pub const MAX_REDIRECTS: u8 = 5;
/// The largest file `save_url` writes.
pub const MAX_SAVE: u64 = 50 * 1024 * 1024;
/// The whole time of one save, in milliseconds.
pub const SAVE_MS: u64 = 120_000;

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

/// Which redirects a read follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Follow {
    /// Any checked address: the call ran without a person being asked.
    #[default]
    Any,
    /// Only hops on the site of the first address: a person approved this
    /// call for that address.
    SameSite,
}

/// How a checked address is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadHow<'a> {
    /// Who chose the address.
    pub chosen: Chosen,
    /// Which redirects are followed.
    pub follow: Follow,
    /// The site lists every hop is matched against.
    pub sites: &'a SiteRules,
}

/// A page as read. Build with [`Page::new`]; the fields added since the
/// first revision default to false and zero.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Page {
    /// The final address, after redirects.
    pub url: String,
    /// Its title; may be empty.
    pub title: String,
    /// Its readable text, whole. No script ran to make it.
    pub text: String,
    /// The body or the readable text passed a limit and was cut there.
    pub cut: bool,
    /// The page shows its content only when scripts run.
    pub needs_scripts: bool,
    /// How many redirects were followed.
    pub redirects: u8,
}

impl Page {
    /// A page with its address, title and text, and nothing else set.
    pub fn new(url: impl Into<String>, title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            title: title.into(),
            text: text.into(),
            ..Self::default()
        }
    }
}

/// A saved file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The final address.
    pub url: String,
    /// Bytes written.
    pub bytes: u64,
    /// The content type the server gave, lower case, without parameters;
    /// `application/octet-stream` when it gave none.
    pub content_type: String,
}

/// Reaching the web for the web kit. Everything it returns is untrusted
/// content; the rules every implementation keeps are those of
/// `docs/kits-web.md` and are rows of [`contract::egress`].
///
/// **Address rules.** Secure addresses only. A name is resolved once and
/// its first eight answers are looked at: one that is not public refuses
/// it. The connection goes to the address that was checked. A host that
/// was public and later answers privately is refused from then on. Every
/// redirect hop is parsed, classified, matched against the site lists,
/// checked and pinned the same way.
///
/// **Request rules.** One read request per hop, with no cookies, no
/// credentials and no referrer; 30 s for the whole read; a declared
/// length over 5 MiB is refused before the body, an undeclared one is cut
/// there and marked; at most five redirects; a site's crawler rules are
/// obeyed unless the person chose the address.
pub trait Egress: Send + Sync {
    /// Check `url` under the address rules for `app`, and pin the network
    /// address it will be fetched from.
    fn check<'a>(&'a self, app: &'a AppId, url: &'a str) -> BoxFuture<'a, WebResult<Checked>>;

    /// Fetch a checked address under the request rules and give its
    /// readable text. Kept for older callers; no tool calls it.
    fn read<'a>(&'a self, at: &'a Checked, chosen: Chosen) -> BoxFuture<'a, WebResult<Page>>;

    /// Read under a follow mode and site lists. The tools call only this.
    /// The default ignores both and calls [`read`](Self::read); a service
    /// that keeps the default fails the contract suite.
    fn read_with<'a>(
        &'a self,
        at: &'a Checked,
        how: ReadHow<'a>,
    ) -> BoxFuture<'a, WebResult<Page>> {
        self.read(at, how.chosen)
    }

    /// Fetch a checked address under the request rules, in
    /// [`Follow::SameSite`] mode, and write the body to a new file at `to`.
    /// A site's crawler rules are obeyed as for a read: unless the person
    /// chose the address. At most [`MAX_SAVE`] bytes and [`SAVE_MS`]; on
    /// any failure no file is left.
    fn save<'a>(
        &'a self,
        at: &'a Checked,
        chosen: Chosen,
        sites: &'a SiteRules,
        to: &'a crate::files::Place,
    ) -> BoxFuture<'a, WebResult<Saved>> {
        let _ = (at, chosen, sites, to);
        Box::pin(async {
            Err(WebError::new(
                web_errors::FAILED,
                "Saving files is not available here.",
            ))
        })
    }

    /// Whether [`save`](Self::save) is implemented; `save_url` is
    /// registered only when it is.
    fn saves(&self) -> bool {
        false
    }

    /// Which backend serves it, for the result's meta.
    fn backend(&self) -> &'static str {
        "host"
    }
}

/// How recent search results must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recent {
    /// The last day.
    Day,
    /// The last week.
    Week,
    /// The last month.
    Month,
    /// The last year.
    Year,
}

impl Recent {
    /// Every value, in the order the error text names them.
    pub const ALL: [Recent; 4] = [Recent::Day, Recent::Week, Recent::Month, Recent::Year];

    /// `day`, `week`, `month`, `year`.
    pub fn name(self) -> &'static str {
        match self {
            Recent::Day => "day",
            Recent::Week => "week",
            Recent::Month => "month",
            Recent::Year => "year",
        }
    }

    /// The value with this name.
    pub fn named(name: &str) -> Option<Recent> {
        Self::ALL.into_iter().find(|r| r.name() == name)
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
    /// The day it was published, as `YYYY-MM-DD`, when the provider knows.
    pub published: Option<String>,
}

/// What a provider did with a search.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Found {
    /// Best first, never more than asked.
    pub hits: Vec<SearchHit>,
    /// Whether the recency value was applied.
    pub recent_applied: bool,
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

    /// Search with a recency filter. The tools call only this. The
    /// default ignores `recent` and reports it as not applied.
    fn search_recent<'a>(
        &'a self,
        app: &'a AppId,
        query: &'a str,
        max: usize,
        recent: Option<Recent>,
    ) -> BoxFuture<'a, WebResult<Found>> {
        let _ = recent;
        Box::pin(async move {
            let hits = self.search(app, query, max).await?;
            Ok(Found {
                hits,
                recent_applied: false,
            })
        })
    }
}
