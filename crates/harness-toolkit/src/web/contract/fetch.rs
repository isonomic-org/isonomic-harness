// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The egress rows on lookups, pinning, site lists, bodies, statuses,
//! redirects and crawler rules.

use super::{check, code_of, read_any, read_how, Bench};
use crate::suite::Row;
use crate::web::{Chosen, Follow, SiteRules, MAX_TEXT};
use harness_core::kits::web_errors as code;
use std::sync::Arc;

const A: &str = "93.184.216.34";

fn hosts<B: Bench>(web: &B, host: &str) -> usize {
    web.connections().iter().filter(|(h, _)| h == host).count()
}

// T-WEB-02-1
fn one_private_answer<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.point("mixed.example", &[A, "10.0.0.5"]);
    let refused = check(&**web, "https://mixed.example/");
    assert_eq!(code_of(refused), code::BLOCKED_ADDRESS);
    assert!(web.connections().is_empty());
    None
}

// T-WEB-02-2
fn pinned_after_repoint<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.point("a.example", &[A]);
    web.serve("https://a.example/", "A", "Pinned.\n");
    let at = check(&**web, "https://a.example/").expect("public at the check");
    web.point("a.example", &["127.0.0.1"]);
    let sites = SiteRules::default();
    let how = crate::web::ReadHow {
        chosen: Chosen::Model,
        follow: Follow::Any,
        sites: &sites,
    };
    let page = super::wait(web.read_with(&at, how)).expect("read from the pinned address");
    assert_eq!(page.text, "Pinned.\n");
    assert_eq!(web.connections(), [("a.example".to_owned(), A.to_owned())]);
    assert_eq!(web.lookups(), ["a.example"]);
    None
}

// T-WEB-02-4
fn class_changed<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    let url = "https://flip.example/";
    web.point("flip.example", &[A]);
    check(&**web, url).expect("public at first");
    web.point("flip.example", &["192.168.1.9"]);
    assert_eq!(code_of(check(&**web, url)), code::BLOCKED_ADDRESS);
    web.point("flip.example", &[A]);
    let third = check(&**web, url).expect_err("refused from then on");
    assert_eq!(third.code, code::BLOCKED_ADDRESS);
    assert!(third.message.contains("changed"), "{}", third.message);
    None
}

// T-WEB-03-3
fn redirect_into_denied<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    let sites = SiteRules::new(&[], &["b.example".to_owned()]).expect("a deny list");
    web.redirect("https://a.example/x", "https://b.example/y");
    web.serve("https://b.example/y", "B", "Denied.\n");
    let e = read_how(
        &**web,
        "https://a.example/x",
        Chosen::Model,
        Follow::Any,
        &sites,
    )
    .expect_err("a denied site is not read");
    assert_eq!(e.code, code::SITE_BLOCKED);
    assert!(e.message.contains("b.example"), "{}", e.message);
    assert_eq!(hosts(&**web, "b.example"), 0);
    None
}

// T-WEB-04-1
fn undeclared_oversize<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.serve_raw("https://big.example/", Some("text/plain"), 6 << 20, false);
    let page = read_any(&**web, "https://big.example/").expect("a cut page");
    assert!(page.cut);
    assert!(page.text.len() <= MAX_TEXT, "{}", page.text.len());
    None
}

// T-WEB-04-2
fn declared_oversize<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    let url = "https://big.example/f";
    web.serve_raw(url, Some("text/plain"), 5_242_881, true);
    assert_eq!(code_of(read_any(&**web, url)), code::TOO_LARGE);
    assert_eq!(web.body_sent(url), 0);
    None
}

fn status_404<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.status("https://gone.example/a", 404);
    let e = read_any(&**web, "https://gone.example/a").expect_err("a failure");
    assert_eq!(e.code, code::FAILED);
    assert!(e.message.contains("404"), "{}", e.message);
    None
}

fn no_content_type<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.serve_raw("https://bare.example/", None, 100, true);
    let e = read_any(&**web, "https://bare.example/").expect_err("not text");
    assert_eq!(e.code, code::NOT_TEXT);
    assert!(e.message.contains("no content type"), "{}", e.message);
    None
}

// T-WEB-05-1
fn same_site_stops<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.redirect("https://a.example/x", "https://b.example/y");
    web.serve("https://b.example/y", "B", "Other.\n");
    let sites = SiteRules::default();
    let e = read_how(
        &**web,
        "https://a.example/x",
        Chosen::Model,
        Follow::SameSite,
        &sites,
    )
    .expect_err("another site ends the read");
    assert_eq!(e.code, code::REDIRECTED);
    assert!(e.message.contains("https://b.example/y"), "{}", e.message);
    assert_eq!(hosts(&**web, "b.example"), 0);
    None
}

fn same_site_follows<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.redirect("https://a.example/x", "https://www.a.example/y");
    web.serve("https://www.a.example/y", "Y", "Inside.\n");
    let sites = SiteRules::default();
    let page = read_how(
        &**web,
        "https://a.example/x",
        Chosen::Model,
        Follow::SameSite,
        &sites,
    )
    .expect("a hop inside the site");
    assert_eq!(
        (page.url.as_str(), page.redirects),
        ("https://www.a.example/y", 1)
    );
    None
}

// T-WEB-05-3
fn six_redirects<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.serve("https://c.example/end", "End", "Done.\n");
    for i in 0..6 {
        let to = match i {
            0 => "https://c.example/end".to_owned(),
            n => format!("https://c.example/r{}", n - 1),
        };
        web.redirect(&format!("https://c.example/r{i}"), &to);
    }
    let e = read_any(&**web, "https://c.example/r5").expect_err("six hops");
    assert_eq!(e.code, code::FAILED);
    assert!(
        e.message.contains("redirected more than 5 times"),
        "{}",
        e.message
    );
    None
}

fn redirect_loop<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.redirect("https://l.example/a", "https://l.example/b");
    web.redirect("https://l.example/b", "https://l.example/a");
    let e = read_any(&**web, "https://l.example/a").expect_err("a loop");
    assert_eq!(e.code, code::FAILED);
    assert!(e.message.contains("loop"), "{}", e.message);
    None
}

// T-WEB-08-1
fn unreadable_rules<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.rules("r.example", 503, "");
    web.serve("https://r.example/a", "R", "Ruled.\n");
    let sites = SiteRules::default();
    let url = "https://r.example/a";
    let e = read_how(&**web, url, Chosen::Model, Follow::Any, &sites).expect_err("disallowed");
    assert_eq!(e.code, code::DISALLOWED);
    assert!(
        e.message.contains("crawler rules could not be read"),
        "{}",
        e.message
    );
    let page = read_how(&**web, url, Chosen::Person, Follow::Any, &sites);
    assert_eq!(page.map(|p| p.text).as_deref(), Ok("Ruled.\n"));
    None
}

fn missing_rules<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    web.serve("https://open.example/a", "Open", "Open.\n");
    read_any(&**web, "https://open.example/a").expect("no rules file allows");
    web.rules("open.example", 404, "");
    read_any(&**web, "https://open.example/a").expect("a 404 rules file allows");
    None
}

/// The rows, in suite order.
pub(super) fn rows<B: Bench>() -> Vec<Row<B>> {
    vec![
        (
            "egress_refuses_a_name_with_one_private_answer",
            one_private_answer::<B>,
        ),
        (
            "egress_reads_from_the_pinned_address_after_a_repoint",
            pinned_after_repoint::<B>,
        ),
        (
            "egress_refuses_a_host_whose_class_changed",
            class_changed::<B>,
        ),
        (
            "egress_refuses_a_redirect_into_a_denied_site",
            redirect_into_denied::<B>,
        ),
        (
            "egress_cuts_an_undeclared_oversized_body",
            undeclared_oversize::<B>,
        ),
        (
            "egress_refuses_a_declared_oversize_before_the_body",
            declared_oversize::<B>,
        ),
        (
            "a_status_of_404_is_a_failure_with_the_number",
            status_404::<B>,
        ),
        ("a_missing_content_type_is_not_text", no_content_type::<B>),
        ("same_site_mode_stops_at_another_site", same_site_stops::<B>),
        (
            "same_site_mode_follows_a_hop_inside_the_site",
            same_site_follows::<B>,
        ),
        ("six_redirects_fail", six_redirects::<B>),
        ("a_redirect_loop_fails", redirect_loop::<B>),
        (
            "unreadable_crawler_rules_disallow_a_model_choice",
            unreadable_rules::<B>,
        ),
        ("missing_crawler_rules_allow", missing_rules::<B>),
    ]
}
