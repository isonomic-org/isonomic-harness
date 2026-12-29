// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The surface rows on actions: typing, choosing, waiting by the
//! service's clock, and elements in another site's frame.

use super::{act, code_of, open, s, target, wait, Bench};
use crate::browser::{Action, Doc};
use crate::suite::Row;
use harness_core::kits::browser_errors as code;
use std::sync::Arc;

pub(super) fn rows<B: Bench + 'static>() -> Vec<Row<B>> {
    vec![
        ("type_replaces_the_field_content", typing::<B>),
        (
            "ambiguous_option_is_refused_with_both_labels",
            ambiguous::<B>,
        ),
        ("wait_returns_when_the_text_appears", appears::<B>),
        ("wait_that_times_out_is_not_an_error", times_out::<B>),
        (
            "target_in_a_foreign_frame_carries_the_frame_site",
            frame::<B>,
        ),
    ]
}

// T-WEB-17-1
fn typing<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    b.serve_doc(
        "https://form.example/",
        Doc::new("Form").field("Name").holding("old"),
    );
    let view = open(&**b, "https://form.example/");
    let acted = act(&**b, &view, "Name", Action::Type, "new text").expect("typed");
    assert!(
        acted
            .view
            .text
            .contains("- textbox \"Name\" = \"new text\" [ref=e1]"),
        "{}",
        acted.view.text
    );
    None
}

// T-WEB-17-3
fn ambiguous<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let doc = Doc::new("Form")
        .field("Name")
        .select("Country", &["Canada", "Cancel"]);
    b.serve_doc("https://form.example/", doc);
    let view = open(&**b, "https://form.example/");
    let picked = act(&**b, &view, "Country", Action::Select, "Can").expect_err("two match");
    assert_eq!(picked.code, code::FAILED);
    assert_eq!(
        picked.message,
        "Two options contain \"Can\": Canada, Cancel. Give the whole label."
    );
    None
}

fn order<B: Bench>(b: &B, reveals: bool) -> crate::browser::View {
    let mut doc = Doc::new("Checkout").button("Order", None);
    if reveals {
        doc = doc.reveals("Order confirmed", 4_000);
    }
    b.serve_doc("https://shop.example/", doc);
    let view = open(b, "https://shop.example/");
    act(b, &view, "Order", Action::Click, "")
        .expect("clicked")
        .view
}

// T-WEB-18-1
fn appears<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let view = order(&**b, true);
    let start = b.now();
    let at = wait(b.target(&s("s1"), &view.page, None, Action::Wait)).expect("a page action");
    let waited = wait(b.act(&at, Action::Wait, "Order confirmed")).expect("waited");
    assert_eq!(b.now() - start, 4_000);
    assert_eq!(waited.changed, "\"Order confirmed\" appeared.");
    None
}

// T-WEB-18-2
fn times_out<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let view = order(&**b, false);
    let start = b.now();
    let at = wait(b.target(&s("s1"), &view.page, None, Action::Wait)).expect("a page action");
    let waited = wait(b.act(&at, Action::Wait, "Order confirmed")).expect("a wait never fails");
    assert_eq!(b.now() - start, 30_000);
    assert_eq!(
        waited.changed,
        "\"Order confirmed\" did not appear in 30 s."
    );
    assert_eq!(waited.view.page, view.page);
    None
}

// T-WEB-21-1
fn frame<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let doc = Doc::new("Shop")
        .heading("Basket")
        .frame("Payment", Some("pay.example"))
        .field("Card number")
        .end_frame();
    b.serve_doc("https://shop.example/", doc);
    let view = open(&**b, "https://shop.example/");
    assert_eq!(view.frame_sites, ["pay.example"]);
    let at = target(&**b, "s1", &view, "Card number", Action::Type).expect("a field");
    assert_eq!(at.site, "pay.example");
    assert_eq!(at.within.as_deref(), Some("shop.example"));
    assert_eq!(at.label, "textbox \"Card number\"");
    assert_eq!(
        code_of(wait(b.target(
            &s("s1"),
            &view.page,
            Some("e99"),
            Action::Click
        ))),
        code::STALE_REF
    );
    None
}
