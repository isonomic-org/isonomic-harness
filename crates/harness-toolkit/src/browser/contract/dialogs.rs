// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The surface rows on dialogs: a held confirm, a closed alert, and a
//! prompt answered with its default.

use super::{act, code_of, open, s, target, wait, Bench};
use crate::browser::{Action, DialogKind, Doc};
use crate::suite::Row;
use harness_core::kits::browser_errors as code;
use std::sync::Arc;

pub(super) fn rows<B: Bench + 'static>() -> Vec<Row<B>> {
    vec![
        ("confirm_is_held_and_blocks_other_actions", confirm::<B>),
        ("alert_is_closed_and_reported", alert::<B>),
        ("prompt_without_text_sends_the_default", prompt::<B>),
    ]
}

// T-WEB-20-1
fn confirm<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let doc = Doc::new("Basket")
        .button("Delete", None)
        .confirms("Delete this item?")
        .button("Pay", None);
    b.serve_doc("https://shop.example/", doc);
    let view = open(&**b, "https://shop.example/");
    let acted = act(&**b, &view, "Delete", Action::Click, "").expect("clicked");
    let dialog = acted.view.dialog.clone().expect("the confirm is held");
    assert_eq!(
        (dialog.kind, dialog.text.as_str()),
        (DialogKind::Confirm, "Delete this item?")
    );
    let other = target(&**b, "s1", &acted.view, "Pay", Action::Click);
    assert_eq!(code_of(other), code::DIALOG_OPEN);
    None
}

// T-WEB-20-2
fn alert<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let doc = Doc::new("Form").button("Save", None).alerts("Saved.");
    b.serve_doc("https://form.example/", doc);
    let view = open(&**b, "https://form.example/");
    let acted = act(&**b, &view, "Save", Action::Click, "").expect("clicked");
    assert!(
        acted
            .changed
            .ends_with("The page showed a message: \"Saved.\""),
        "{}",
        acted.changed
    );
    assert_eq!(acted.view.dialog, None);
    None
}

// T-WEB-20-4
fn prompt<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let doc = Doc::new("Order")
        .button("Amount", None)
        .prompts("How many?", "10");
    b.serve_doc("https://order.example/", doc);
    let view = open(&**b, "https://order.example/");
    act(&**b, &view, "Amount", Action::Click, "").expect("clicked");
    let at = wait(b.target(&s("s1"), &view.page, None, Action::Accept)).expect("a held prompt");
    assert_eq!(at.label, "dialog");
    let answered = wait(b.act(&at, Action::Accept, "")).expect("answered");
    assert_eq!(answered.changed, "Accepted the dialog \"How many?\".");
    assert_eq!(b.answers(), ["10"]);
    None
}
