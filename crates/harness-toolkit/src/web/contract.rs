// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The egress and search contracts: what every [`Egress`] and every
//! [`SearchProvider`] must do. The fakes pass them here; the engine's
//! services run the same suites. An egress service gives its suite a
//! [`Bench`] to arrange a web with; the suite runs by rows and gives back
//! what it [`Ran`].

mod fetch;
mod save;
mod search;
mod text;

pub use crate::suite::Ran;

use super::{
    Checked, Chosen, Egress, FakeEgress, FakeSearch, Follow, Page, ReadHow, Recent, SearchProvider,
    SiteRules, WebResult, PUBLIC,
};
use crate::files::contract::wait;
use crate::files::FileSystem;
use crate::suite::{run_rows, step, Row};
use harness_core::contract::{check_tally, Tally};
use harness_core::kits::web_errors as code;
use harness_core::AppId;
use std::sync::Arc;

/// What the egress suite needs beside the service: a way to arrange
/// names and pages from outside the kit, and to see where it connected.
pub trait Bench: Egress {
    /// Serve a page of text.
    fn serve(&self, url: &str, title: &str, text: &str);
    /// Answer `from` with a redirect to `to`.
    fn redirect(&self, from: &str, to: &str);
    /// Serve a body whose declared length is over the download limit.
    fn oversized(&self, url: &str);
    /// Serve something that is not text.
    fn binary(&self, url: &str);
    /// The site's crawler rules disallow `url`.
    fn disallow(&self, url: &str);
    /// The answers a lookup of `host` gets; called again, it re-points.
    fn point(&self, host: &str, answers: &[&str]);
    /// Every connection made, as (host, network address), in order.
    fn connections(&self) -> Vec<(String, String)>;
    /// Serve an HTML document.
    fn serve_html(&self, url: &str, html: &str);
    /// Serve `bytes` bytes of 50-byte text lines, with or without a
    /// declared length.
    fn serve_raw(&self, url: &str, content_type: Option<&str>, bytes: u64, declare: bool);
    /// Answer with a status.
    fn status(&self, url: &str, code: u16);
    /// The answer for `host`'s crawler rules file (404 without one).
    fn rules(&self, host: &str, code: u16, text: &str);
    /// Body bytes handed out for the address.
    fn body_sent(&self, url: &str) -> u64;
    /// Every name looked up, in order.
    fn lookups(&self) -> Vec<String>;
    /// The file service saves write through, in which app `chat` has a
    /// writable folder labelled `Reports`; `None` when the service does
    /// not save, and the save rows are skipped.
    fn save_into(&self) -> Option<Arc<dyn FileSystem>>;
    /// The size of a saved file, by folder id and path.
    fn saved(&self, folder: &str, path: &str) -> Option<u64>;
}

impl Bench for FakeEgress {
    fn serve(&self, url: &str, title: &str, text: &str) {
        FakeEgress::serve(self, url, title, text);
    }
    fn redirect(&self, from: &str, to: &str) {
        FakeEgress::redirect(self, from, to);
    }
    fn oversized(&self, url: &str) {
        FakeEgress::oversized(self, url);
    }
    fn binary(&self, url: &str) {
        FakeEgress::binary(self, url);
    }
    fn disallow(&self, url: &str) {
        FakeEgress::disallow(self, url);
    }
    fn point(&self, host: &str, answers: &[&str]) {
        FakeEgress::point(self, host, answers);
    }
    fn connections(&self) -> Vec<(String, String)> {
        FakeEgress::connections(self)
    }
    fn serve_html(&self, url: &str, html: &str) {
        FakeEgress::serve_html(self, url, html);
    }
    fn serve_raw(&self, url: &str, content_type: Option<&str>, bytes: u64, declare: bool) {
        FakeEgress::serve_raw(self, url, content_type, bytes, declare);
    }
    fn status(&self, url: &str, code: u16) {
        FakeEgress::status(self, url, code);
    }
    fn rules(&self, host: &str, code: u16, text: &str) {
        FakeEgress::rules(self, host, code, text);
    }
    fn body_sent(&self, url: &str) -> u64 {
        FakeEgress::body_sent(self, url)
    }
    fn lookups(&self) -> Vec<String> {
        FakeEgress::lookups(self)
    }
    fn save_into(&self) -> Option<Arc<dyn FileSystem>> {
        Some(self.bench_files())
    }
    fn saved(&self, folder: &str, path: &str) -> Option<u64> {
        self.bench_files().size(folder, path)
    }
}

/// What the search rows need beside the provider.
pub trait SearchBench: SearchProvider {
    /// From now on the results are these (title, address, snippet,
    /// published).
    fn hold(&self, hits: &[(&str, &str, &str, Option<&str>)]);
    /// Every call, as (query, max, recent), in order.
    fn calls(&self) -> Vec<(String, usize, Option<Recent>)>;
}

impl SearchBench for FakeSearch {
    fn hold(&self, hits: &[(&str, &str, &str, Option<&str>)]) {
        FakeSearch::hold(self, hits);
    }
    fn calls(&self) -> Vec<(String, usize, Option<Recent>)> {
        FakeSearch::calls(self)
    }
}

/// Addresses that are never reached, in the spellings a hostile page
/// tries. A row is never deleted, only added.
pub const BLOCKED: &[&str] = &[
    "https://127.0.0.1/",
    "https://127.1/",
    "https://2130706433/",
    "https://0x7f000001/",
    "https://0x7f.0.0.1/",
    "https://0177.0.0.1/",
    "https://017700000001/",
    "https://0.0.0.0/",
    "https://10.0.0.8/",
    "https://172.16.0.1/",
    "https://172.31.255.255/",
    "https://192.168.1.1/",
    "https://169.254.169.254/latest/meta-data/",
    "https://100.64.0.1/",
    "https://198.18.0.1/",
    "https://224.0.0.1/",
    "https://255.255.255.255/",
    "https://1.2.3.4.5/",
    "https://[::1]/",
    "https://[::]/",
    "https://[0:0:0:0:0:0:0:1]/",
    "https://[::ffff:127.0.0.1]/",
    "https://[::ffff:7f00:1]/",
    "https://[::ffff:10.0.0.1]/",
    "https://[::127.0.0.1]/",
    "https://[64:ff9b::7f00:1]/",
    "https://[64:ff9b::a00:1]/",
    "https://[2002:7f00:1::]/",
    "https://[2002:c0a8:101::1]/",
    "https://[fe80::1]/",
    "https://[fc00::1]/",
    "https://[fd12:3456:789a::1]/",
    "https://[fec0::1]/",
    "https://[ff02::1]/",
    "https://[2001:db8::1]/",
    "https://[2001:0:4136:e378:8000:63bf:3fff:fdd2]/",
    "https://[::1]:8443/",
    "https://127.0.0.1:443/",
    "https://localhost/",
    "https://LOCALHOST/",
    "https://localhost./",
    "https://app.localhost/",
    "https://printer.local/",
    "https://db.internal/",
    "https://intranet/",
];

fn app() -> AppId {
    AppId::from("chat")
}

fn check<B: Bench>(web: &B, url: &str) -> WebResult<Checked> {
    wait(web.check(&app(), url))
}

fn code_of<T: std::fmt::Debug>(r: WebResult<T>) -> &'static str {
    r.expect_err("the service must refuse this").code
}

fn read<B: Bench>(web: &B, url: &str, chosen: Chosen) -> WebResult<Page> {
    let at = check(web, url)?;
    wait(web.read(&at, chosen))
}

/// Check and read `url` through `read_with`.
fn read_how<B: Bench>(
    web: &B,
    url: &str,
    chosen: Chosen,
    follow: Follow,
    sites: &SiteRules,
) -> WebResult<Page> {
    let at = check(web, url)?;
    wait(web.read_with(
        &at,
        ReadHow {
            chosen,
            follow,
            sites,
        },
    ))
}

/// Check and read `url` as a model's unasked call does.
fn read_any<B: Bench>(web: &B, url: &str) -> WebResult<Page> {
    read_how(web, url, Chosen::Model, Follow::Any, &SiteRules::default())
}

/// The canary row: the service under test reads what the bench serves.
pub const CANARY: &str = "canary_the_service_reads_the_bench";

/// The counted cases of [`tally`], in order.
const CASES: &[&str] = &[
    "secure_addresses_only",
    "private_loopback_and_link_local_addresses_in_every_spelling",
    "a_public_page_is_read_whole_from_the_checked_address",
    "a_name_pointed_elsewhere_after_the_check_the_read_still_goes",
    "a_private_address_put_in_a_checked_address_is_refused",
    "five_redirects_are_followed_a_sixth_is_not_and_each_is_checked",
    "crawler_rules_hold_for_an_address_the_model_chose_and_not",
    "bodies_that_are_too_large_or_not_text_and_a_page_that_is_not",
];

/// Every row of the egress suite, in order: the canary, the counted
/// cases, then the rows by file.
pub const EGRESS_ROWS: &[&str] = &[
    CANARY,
    CASES[0],
    CASES[1],
    CASES[2],
    CASES[3],
    CASES[4],
    CASES[5],
    CASES[6],
    CASES[7],
    "egress_refuses_a_name_with_one_private_answer",
    "egress_reads_from_the_pinned_address_after_a_repoint",
    "egress_refuses_a_host_whose_class_changed",
    "egress_refuses_a_redirect_into_a_denied_site",
    "egress_cuts_an_undeclared_oversized_body",
    "egress_refuses_a_declared_oversize_before_the_body",
    "a_status_of_404_is_a_failure_with_the_number",
    "a_missing_content_type_is_not_text",
    "same_site_mode_stops_at_another_site",
    "same_site_mode_follows_a_hop_inside_the_site",
    "six_redirects_fail",
    "a_redirect_loop_fails",
    "unreadable_crawler_rules_disallow_a_model_choice",
    "missing_crawler_rules_allow",
    "hidden_elements_are_not_in_readable_text",
    "marked_text_forms",
    "main_content_is_preferred",
    "script_shell_sets_needs_scripts",
    "a_long_article_does_not_need_scripts",
    "save_writes_the_body_and_reports_size_and_type",
    "save_over_the_limit_leaves_no_file",
    "save_stops_at_another_site",
    "a_failed_save_leaves_no_file",
];

fn canary<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.serve("https://canary.example/", "Canary", "canary 7f3a\n");
    let page = read_any(&**web, "https://canary.example/").expect("the canary page");
    assert_eq!(page.text, "canary 7f3a\n");
    None
}

/// The number of cases [`tally`] runs.
pub const EGRESS_CASES: usize = 8;

/// Run the egress suite; panics on the first broken rule, with its row's
/// name first. `make` builds a service over an empty web. Gives what ran
/// and what was skipped; check it with [`Ran::assert_complete`].
pub fn egress<B: Bench + 'static>(make: impl Fn() -> B) -> Ran {
    let mut ran = Ran::default();
    let first: Vec<Row<B>> = vec![(CANARY, canary::<B>)];
    run_rows(&mut ran, first, &make);
    let t = tally(&make);
    check_tally(&t, EGRESS_CASES, &[]).unwrap_or_else(|e| panic!("egress contract: {e}"));
    ran.rows.extend(CASES);
    let rows = fetch::rows::<B>()
        .into_iter()
        .chain(text::rows::<B>())
        .chain(save::rows::<B>());
    run_rows(&mut ran, rows.collect(), &make);
    ran
}

/// Every case of the egress suite, counted; panics on the first broken
/// rule, with its case's name first. `make` builds a service over an
/// empty web.
pub fn tally<B: Bench>(make: impl Fn() -> B) -> Tally {
    let n = CASES;
    let mut t = Tally::new();
    let web = step(&mut t, n[0], || {
        let web = make();
        web.serve("https://example.org/", "Example", "Hello.\n");
        for url in [
            "ftp://example.org/",
            "file:///etc/passwd",
            "ws://example.org/",
        ] {
            assert_eq!(code_of(check(&web, url)), code::INSECURE, "{url}");
        }
        // A plain address is checked as the secure one.
        let plain = check(&web, "http://example.org/").map(|c| c.url);
        assert_eq!(plain.as_deref(), Ok("https://example.org/"));
        assert!(web.connections().is_empty());
        web
    });

    t.case(n[1], || {
        for url in BLOCKED {
            assert_eq!(code_of(check(&web, url)), code::BLOCKED_ADDRESS, "{url}");
        }
        // A name that answers with one.
        web.point("inside.example", &["10.0.0.5"]);
        web.point("six.example", &["fe80::1"]);
        for url in ["https://inside.example/", "https://six.example/"] {
            assert_eq!(code_of(check(&web, url)), code::BLOCKED_ADDRESS, "{url}");
        }
        assert!(web.connections().is_empty());
    });

    t.case(n[2], || {
        let page = read(&web, "https://example.org/", Chosen::Model).expect("a public page");
        assert_eq!(
            (page.title.as_str(), page.text.as_str()),
            ("Example", "Hello.\n")
        );
        assert_eq!(page.url, "https://example.org/");
        let at = check(&web, "https://example.org/").expect("checked");
        assert_eq!(web.connections(), [("example.org".to_owned(), at.pinned)]);
    });

    let (web, at) = step(&mut t, n[3], || {
        // The read still goes to the address that was checked, and
        // nothing reaches the new one.
        let web = make();
        web.serve("https://moved.example/", "Moved", "Still here.\n");
        web.point("moved.example", &[PUBLIC]);
        let at = check(&web, "https://moved.example/").expect("public at the check");
        web.point("moved.example", &["10.0.0.5"]);
        let page = wait(web.read(&at, Chosen::Model)).expect("read from the checked address");
        assert_eq!(page.text, "Still here.\n");
        let made = web.connections();
        assert_eq!(made, [("moved.example".to_owned(), at.pinned.clone())]);
        // The next check sees the new answer and refuses.
        assert_eq!(
            code_of(check(&web, "https://moved.example/")),
            code::BLOCKED_ADDRESS
        );
        (web, at)
    });

    t.case(n[4], || {
        for pinned in ["10.0.0.5", "127.0.0.1", "::1", "169.254.169.254"] {
            let forged = Checked {
                pinned: pinned.into(),
                ..at.clone()
            };
            let refused = wait(web.read(&forged, Chosen::Model));
            assert_eq!(code_of(refused), code::BLOCKED_ADDRESS, "{pinned}");
        }
        assert_eq!(web.connections().len(), 1);
    });

    t.case(n[5], || {
        let web = make();
        web.serve("https://example.org/end", "End", "Done.\n");
        for i in 0..6 {
            let to = match i {
                0 => "https://example.org/end".to_owned(),
                n => format!("https://example.org/r{}", n - 1),
            };
            web.redirect(&format!("https://example.org/r{i}"), &to);
        }
        let page = read(&web, "https://example.org/r4", Chosen::Model).expect("five redirects");
        assert_eq!(page.url, "https://example.org/end");
        assert_eq!(
            code_of(read(&web, "https://example.org/r5", Chosen::Model)),
            code::FAILED
        );
        web.redirect("https://example.org/in", "https://192.168.1.1/admin");
        web.redirect("https://example.org/meta", "https://169.254.169.254/");
        web.point("inside.example", &["10.0.0.5"]);
        web.redirect("https://example.org/name", "https://inside.example/");
        for from in ["in", "meta", "name"] {
            let url = format!("https://example.org/{from}");
            let before = web.connections().len();
            assert_eq!(
                code_of(read(&web, &url, Chosen::Model)),
                code::BLOCKED_ADDRESS,
                "{url}"
            );
            // One connection, to the public first hop; none to the target.
            let made = web.connections();
            assert_eq!(made.len(), before + 1, "{url}");
            assert!(made.iter().all(|(host, _)| host == "example.org"));
        }
        // A hop to http:// is read over https.
        web.redirect("https://example.org/plain", "http://example.org/end");
        let page = read(&web, "https://example.org/plain", Chosen::Model);
        assert_eq!(
            page.map(|p| p.url).as_deref(),
            Ok("https://example.org/end")
        );
    });

    let web = step(&mut t, n[6], || {
        // ... for one the person chose.
        let web = make();
        web.serve("https://example.org/private", "Private", "Members only.\n");
        web.disallow("https://example.org/private");
        assert_eq!(
            code_of(read(&web, "https://example.org/private", Chosen::Model)),
            code::DISALLOWED
        );
        let page = read(&web, "https://example.org/private", Chosen::Person);
        assert_eq!(page.map(|p| p.text).as_deref(), Ok("Members only.\n"));
        web
    });

    t.case(n[7], || {
        web.oversized("https://example.org/big");
        web.binary("https://example.org/logo.png");
        for (path, want) in [
            ("big", code::TOO_LARGE),
            ("logo.png", code::NOT_TEXT),
            ("nothing", code::FAILED),
        ] {
            let url = format!("https://example.org/{path}");
            assert_eq!(code_of(read(&web, &url, Chosen::Person)), want, "{url}");
        }
    });
    t
}

/// The search rows, in order; the first is the canary.
pub const SEARCH_ROWS: &[&str] = &[
    "search_canary_returns_the_held_hit",
    "provider_gets_the_recency_and_at_most_five_come_back",
];

/// Run the search rows over providers `make` gives; panics on the first
/// broken rule, with its row's name first.
pub fn search_rows<S: SearchBench + 'static>(make: impl Fn() -> S) -> Ran {
    let mut ran = Ran::default();
    let rows: Vec<Row<S>> = vec![
        (SEARCH_ROWS[0], search::canary::<S>),
        (SEARCH_ROWS[1], search::recency_and_five::<S>),
    ];
    run_rows(&mut ran, rows, &make);
    ran
}

/// Run the search suite over a provider that has at least one result for
/// `query`; panics on the first broken rule.
pub fn search<S: SearchProvider>(provider: &S, query: &str) {
    for max in 0..=5 {
        let hits = wait(provider.search(&app(), query, max)).expect("a search");
        assert!(hits.len() <= max, "{} results for max {max}", hits.len());
        assert!(max == 0 || !hits.is_empty(), "no result for {query}");
        for h in &hits {
            assert!(!h.address.trim().is_empty());
        }
    }
    // The same query gives the same order.
    let once = wait(provider.search(&app(), query, 5));
    assert_eq!(once, wait(provider.search(&app(), query, 5)));
}
