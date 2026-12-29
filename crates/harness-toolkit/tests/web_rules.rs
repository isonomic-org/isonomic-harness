// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit's rules at the tool: refused addresses look nothing up,
//! site patterns, plain failures, what the person wrote, and the rate
//! limit.

mod web_common;

use harness_core::kits::web_errors as code;
use harness_core::*;
use harness_toolkit::web::sites::pattern_matches;
use harness_toolkit::web::WebError;
use web_common::{code_of, cx, lines, text, world};

// T-WEB-01-4
#[test]
fn refused_address_makes_no_lookup() {
    let w = world(&[]);
    let done = w.read("https://localhost:8443/admin", &[], 0);
    assert_eq!(code_of(&done), Some(code::BLOCKED_ADDRESS));
    assert!(w.web.lookups().is_empty());
    assert!(w.web.connections().is_empty());
}

// T-WEB-03-1
#[test]
fn site_pattern_matches_host_and_subdomains() {
    let hosts = [
        "example.org",
        "news.example.org",
        "notexample.org",
        "example.org.evil.test",
    ];
    let got: Vec<bool> = hosts
        .iter()
        .map(|h| pattern_matches("example.org", h))
        .collect();
    assert_eq!(got, [true, true, false, false]);
    // `*.` covers only names below.
    assert!(!pattern_matches("*.example.org", "example.org"));
    assert!(pattern_matches("*.example.org", "a.example.org"));
}

// T-WEB-04-4
#[test]
fn read_url_reports_a_timeout_in_plain_words() {
    let w = world(&[]);
    let failed = WebError::new(code::FAILED, "timed out after 30 s");
    w.web.fail("https://slow.example/", failed);
    let done = w.read("https://slow.example/", &[], 0);
    assert_eq!(code_of(&done), Some(code::FAILED));
    assert_eq!(text(&done), "timed out after 30 s");
}

// T-WEB-08-2
#[test]
fn person_wrote_matches_the_normal_form_only() {
    let w = world(&[]);
    let s = SessionId::from("s1");
    w.kit.said(&s, "see https://example.org/a#top please");
    let asked = [
        "https://EXAMPLE.org/a",
        "https://example.org/a/b",
        "https://example.org/",
    ];
    let got: Vec<bool> = asked.iter().map(|u| w.kit.wrote(&s, u)).collect();
    assert_eq!(got, [true, false, false]);
}

/// Ten reads of `https://example.org/1` to `/10`, two seconds apart.
fn ten_reads(w: &web_common::World) {
    for i in 1..=10u64 {
        let url = format!("https://example.org/{i}");
        w.web.serve(&url, "Page", "Text.\n");
        let done = w.read(&url, &[], (i - 1) * 2_000);
        assert_eq!(code_of(&done), None, "{url}");
    }
    w.web.serve("https://example.org/11", "Page", "Text.\n");
}

// T-WEB-09-1
#[test]
fn eleventh_request_in_a_minute_is_refused_with_the_wait() {
    let w = world(&[]);
    ten_reads(&w);
    let done = w.read("https://example.org/11", &[], 21_000);
    assert_eq!(code_of(&done), Some(code::RATE_LIMITED));
    assert_eq!(
        text(&done),
        "10 requests to example.org in the last minute. Wait 39 s."
    );
    assert_eq!(w.web.connections().len(), 10);
}

// T-WEB-09-2
#[test]
fn window_slides_after_sixty_seconds() {
    let w = world(&[]);
    ten_reads(&w);
    let done = w.read("https://example.org/11", &[], 61_000);
    assert_eq!(code_of(&done), None);
    assert_eq!(w.web.connections().len(), 11);
}

// T-WEB-09-3
#[test]
fn cached_parts_do_not_count_and_new_hosts_do() {
    let w = world(&[]);
    for i in 1..=10u64 {
        let url = format!("https://example.org/{i}");
        w.web.serve(&url, "Long", &lines(10_000));
        assert_eq!(code_of(&w.read(&url, &[], i * 1_000)), None, "{url}");
    }
    // The cache keeps eight pages, so the newest is the one still kept.
    let part = [("part", Value::from(2u64))];
    let done = w.read("https://example.org/10", &part, 10_500);
    assert_eq!(code_of(&done), None);
    w.web.serve("https://other.example/", "Other", "Text.\n");
    assert_eq!(
        code_of(&w.read("https://other.example/", &[], 10_600)),
        None
    );
    w.web.serve("https://example.org/12", "Page", "Text.\n");
    let done = w.run(
        "read_url",
        &Value::object([("url", Value::from("https://example.org/12"))]),
        &cx("c2", None, 10_700),
    );
    assert_eq!(code_of(&done), Some(code::RATE_LIMITED));
}
