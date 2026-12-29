// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The surface rows on pages: how many a session has, how long an
//! unused one lives, pages a page opens, and refused sub-resources.

use super::{act, code_of, open, s, wait, Bench, HOME, RESULTS};
use crate::browser::{Doc, IDLE_MS};
use crate::suite::Row;
use harness_core::kits::browser_errors as code;
use std::sync::Arc;

pub(super) fn rows<B: Bench + 'static>() -> Vec<Row<B>> {
    vec![
        (
            "fourth_page_is_refused_and_reuse_is_not_a_fourth",
            fourth::<B>,
        ),
        ("idle_page_is_closed_after_thirty_minutes", idle::<B>),
        (
            "page_opened_by_a_page_takes_a_slot_or_is_closed",
            opened::<B>,
        ),
        (
            "blocked_sub_resources_are_counted_in_the_head",
            blocked::<B>,
        ),
    ]
}

fn shop<B: Bench>(b: &B) {
    b.serve_doc(HOME, Doc::new("Shop").heading("Shop"));
    b.serve_doc(RESULTS, Doc::new("Results").heading("Results"));
}

// T-WEB-14-1
fn fourth<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    shop(&**b);
    let ids: Vec<String> = (0..3).map(|_| open(&**b, HOME).page).collect();
    let more = wait(b.open(&s("s1"), HOME, None));
    assert_eq!(code_of(more), code::TOO_MANY);
    let reused = wait(b.open(&s("s1"), RESULTS, Some(&ids[1]))).expect("reuse opens");
    assert_eq!(reused.page, ids[1]);
    assert_eq!(b.pages(&s("s1")).len(), 3);
    None
}

// T-WEB-14-2
fn idle<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    shop(&**b);
    let minute = 60_000;
    let first = open(&**b, HOME).page;
    b.advance(26 * minute);
    let second = open(&**b, RESULTS).page;
    b.advance(5 * minute);
    assert!(31 * minute >= IDLE_MS);
    let gone = wait(b.read(&s("s1"), &first)).expect_err("closed for want of use");
    assert_eq!(gone.code, code::UNKNOWN_PAGE);
    assert_eq!(
        gone.message,
        format!("{first} was closed after 30 minutes without use. Open it again.")
    );
    let left: Vec<String> = b.pages(&s("s1")).into_iter().map(|p| p.page).collect();
    assert_eq!(left, [second]);
    None
}

// T-WEB-14-3
fn opened<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    shop(&**b);
    let doc = Doc::new("Opener").button("New", None).opens_page(RESULTS);
    b.serve_doc("https://opener.example/", doc);
    let opener = open(&**b, "https://opener.example/");
    open(&**b, HOME);
    let first = act(&**b, &opener, "New", crate::browser::Action::Click, "").expect("clicked");
    assert!(
        first.changed.ends_with("The page opened p3."),
        "{}",
        first.changed
    );
    assert_eq!(b.pages(&s("s1")).len(), 3);
    let now = wait(b.read(&s("s1"), &opener.page)).expect("still open");
    let second = act(&**b, &now, "New", crate::browser::Action::Click, "").expect("clicked");
    assert!(
        second
            .changed
            .ends_with("The page tried to open another page; three are already open."),
        "{}",
        second.changed
    );
    assert_eq!(b.pages(&s("s1")).len(), 3);
    None
}

// T-WEB-21-3
fn blocked<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let images = [
        "http://10.0.0.1/a.png",
        "http://10.0.0.1/b.png",
        "http://10.0.0.1/c.png",
    ];
    let doc = Doc::new("Gallery").heading("Gallery").requests(&images);
    b.serve_doc("https://gallery.example/", doc);
    let view = open(&**b, "https://gallery.example/");
    assert_eq!(view.blocked, 3);
    assert!(!b.connections().iter().any(|h| h.contains("10.0.0.1")));
    None
}
