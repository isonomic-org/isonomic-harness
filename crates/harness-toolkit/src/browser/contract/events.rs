// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The surface rows on what a page does by itself: console errors, a
//! download and a hand-off to another application.

use super::{act, open, Bench};
use crate::browser::{Action, Doc};
use crate::suite::Row;
use std::sync::Arc;

pub(super) fn rows<B: Bench + 'static>() -> Vec<Row<B>> {
    vec![
        ("new_errors_are_counted_in_the_action_head", errors::<B>),
        (
            "page_started_download_is_cancelled_and_reported",
            download::<B>,
        ),
        ("application_hand_off_is_refused", hand_off::<B>),
    ]
}

// T-WEB-24-3
fn errors<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    b.serve_doc(
        "https://app.example/",
        Doc::new("App").button("Run", None).raises(2),
    );
    let view = open(&**b, "https://app.example/");
    let acted = act(&**b, &view, "Run", Action::Click, "").expect("clicked");
    assert_eq!(acted.view.new_errors, 2);
    assert!(!acted.changed.contains("Uncaught"), "{}", acted.changed);
    assert!(!acted.view.text.contains("Uncaught"));
    None
}

// T-WEB-26-1
fn download<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let from = "https://files.example/report.pdf";
    let doc =
        Doc::new("Reports")
            .button("Get", None)
            .downloads("report.pdf", "application/pdf", from);
    b.serve_doc("https://files.example/", doc);
    let view = open(&**b, "https://files.example/");
    let acted = act(&**b, &view, "Get", Action::Click, "").expect("clicked");
    let said = "The page tried to download report.pdf (application/pdf) from https://files.example/report.pdf; it was not saved.";
    assert!(acted.changed.contains(said), "{}", acted.changed);
    assert_eq!(b.files_written(), 0);
    None
}

// T-WEB-26-2
fn hand_off<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let doc = Doc::new("Contact")
        .text("Write to us")
        .link("Mail", "mailto:a@b.example");
    b.serve_doc("https://contact.example/", doc);
    let view = open(&**b, "https://contact.example/");
    let acted = act(&**b, &view, "Mail", Action::Click, "").expect("clicked");
    assert!(
        acted
            .changed
            .contains("The page tried to open an application (mailto); that was refused."),
        "{}",
        acted.changed
    );
    assert!(!acted.navigated);
    None
}
