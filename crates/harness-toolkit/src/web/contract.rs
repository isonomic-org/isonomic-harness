// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The egress and search contracts: what every [`Egress`] and every
//! [`SearchProvider`] must do. The fakes pass them here; the engine's
//! services run the same suites. An egress service gives its suite a
//! [`Bench`] to arrange a web with.

use super::{Checked, Chosen, Egress, FakeEgress, SearchProvider, WebResult, PUBLIC};
use crate::files::contract::wait;
use crate::suite::step;
use harness_core::contract::{check_tally, Tally};
use harness_core::kits::web_errors as code;
use harness_core::AppId;

/// What the egress suite needs beside the service: a way to arrange
/// names and pages from outside the kit, and to see where it connected.
pub trait Bench: Egress {
    /// Serve a page of text.
    fn serve(&self, url: &str, title: &str, text: &str);
    /// Answer `from` with a redirect to `to`.
    fn redirect(&self, from: &str, to: &str);
    /// Serve a body over the download limit (or one that never ends).
    fn oversized(&self, url: &str);
    /// Serve something that is not text.
    fn binary(&self, url: &str);
    /// The site's crawler rules disallow `url`.
    fn disallow(&self, url: &str);
    /// The answers `host`'s lookups get, in order; the last repeats.
    fn point(&self, host: &str, answers: &[&str]);
    /// Every connection made, as (host, network address), in order.
    fn connections(&self) -> Vec<(String, String)>;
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

fn read<B: Bench>(web: &B, url: &str, chosen: Chosen) -> WebResult<super::Page> {
    let at = check(web, url)?;
    wait(web.read(&at, chosen))
}

/// The number of cases [`tally`] runs.
pub const EGRESS_CASES: usize = 8;

/// Run the egress suite; panics on the first broken rule, with its case's
/// name first, and when a case did not run. `make` builds a service over
/// an empty web.
pub fn egress<B: Bench>(make: impl Fn() -> B) {
    let t = tally(make);
    check_tally(&t, EGRESS_CASES, &[]).unwrap_or_else(|e| panic!("egress contract: {e}"));
}

/// Every case of the egress suite, counted; panics on the first broken
/// rule, with its case's name first. `make` builds a service over an
/// empty web.
pub fn tally<B: Bench>(make: impl Fn() -> B) -> Tally {
    let mut t = Tally::new();
    let web = step(&mut t, "secure_addresses_only", || {
        let web = make();
        web.serve("https://example.org/", "Example", "Hello.\n");
        for url in ["http://example.org/", "ftp://example.org/", "example.org"] {
            assert_eq!(code_of(check(&web, url)), code::INSECURE, "{url}");
        }
        assert!(web.connections().is_empty());
        web
    });

    let name = "private_loopback_and_link_local_addresses_in_every_spelling";
    t.case(name, || {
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

    let name = "a_public_page_is_read_whole_from_the_address_that_was";
    t.case(name, || {
        let page = read(&web, "https://example.org/", Chosen::Model).expect("a public page");
        assert_eq!(
            (page.title.as_str(), page.text.as_str()),
            ("Example", "Hello.\n")
        );
        assert_eq!(page.url, "https://example.org/");
        let at = check(&web, "https://example.org/").expect("checked");
        assert_eq!(web.connections(), [("example.org".to_owned(), at.pinned)]);
    });

    let name = "a_name_pointed_elsewhere_after_the_check_the_read_still_goes";
    let (web, at) = step(&mut t, name, || {
        // The read still goes to the address that was checked, and
        // nothing reaches the new one.
        let web = make();
        web.serve("https://moved.example/", "Moved", "Still here.\n");
        web.point("moved.example", &[PUBLIC, "10.0.0.5"]);
        let at = check(&web, "https://moved.example/").expect("public at the check");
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

    let name = "whatever_a_caller_puts_in_a_checked_address_a_private_one_is";
    t.case(name, || {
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

    t.case(
        "redirects_five_are_followed_a_sixth_is_not_and_each_is",
        || {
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
            web.redirect("https://example.org/plain", "http://example.org/end");
            assert_eq!(
                code_of(read(&web, "https://example.org/plain", Chosen::Model)),
                code::INSECURE
            );
        },
    );

    let name = "crawler_rules_hold_for_an_address_the_model_chose_and_not";
    let web = step(&mut t, name, || {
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

    let name = "bodies_that_are_too_large_or_not_text_and_a_page_that_is_not";
    t.case(name, || {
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
