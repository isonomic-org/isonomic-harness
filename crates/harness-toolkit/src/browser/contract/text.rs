// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The surface rows on page text: values, options, states and secrets,
//! the line limit, the readable text and the console.

use super::{open, Bench};
use crate::browser::{BrowserKit, Doc, Surface};
use crate::suite::{ctx, run_tool, text_of, Row};
use harness_core::Value;
use std::sync::Arc;

pub(super) fn rows<B: Bench + 'static>() -> Vec<Row<B>> {
    vec![
        (
            "page_text_shows_values_options_states_and_no_secret",
            values::<B>,
        ),
        ("page_text_stops_at_800_lines", many::<B>),
        ("readable_text_comes_from_the_live_document", readable::<B>),
        ("console_keeps_the_last_fifty_messages", console::<B>),
    ]
}

/// Run `page_read` with `input` through the kit over the bench.
pub(super) fn page_read<B: Bench + 'static>(b: &Arc<B>, input: &[(&str, &str)]) -> String {
    let surface: Arc<dyn Surface> = b.clone();
    let tools = BrowserKit::new(surface).tools();
    let tool = tools
        .iter()
        .find(|t| t.spec().name == "page_read")
        .expect("page_read");
    let input = Value::object(input.iter().map(|(k, v)| (*k, Value::from(*v))));
    text_of(&run_tool(tool, &input, &ctx(0, true)))
}

// T-WEB-15-1
fn values<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let countries = [
        "Austria", "Belgium", "Canada", "Denmark", "Egypt", "France", "Ghana", "Haiti", "India",
        "Japan", "Kenya", "Laos",
    ];
    let doc = Doc::new("Sign up")
        .field("Email")
        .holding("a@b.example")
        .select("Country", &countries)
        .checkbox("Remember me")
        .checked()
        .secret("Password")
        .holding("hunter2");
    b.serve_doc("https://signup.example/", doc);
    let view = open(&**b, "https://signup.example/");
    let lines: Vec<&str> = view.text.lines().collect();
    assert!(
        lines.contains(&"- textbox \"Email\" = \"a@b.example\" [ref=e1]"),
        "{}",
        view.text
    );
    let list = lines
        .iter()
        .find(|l| l.starts_with("- combobox \"Country\""));
    assert!(list.expect("the list").ends_with(" | and 7 more [ref=e2]"));
    assert!(lines.contains(&"- checkbox \"Remember me\" [checked] [ref=e3]"));
    assert!(lines.contains(&"- textbox \"Password\" [secret] [ref=e4]"));
    assert!(!view.text.contains("hunter2"));
    None
}

// T-WEB-15-2
fn many<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let mut doc = Doc::new("Links");
    for n in 0..1112 {
        doc = doc.link(&format!("Link {n}"), "https://links.example/");
    }
    b.serve_doc("https://links.example/", doc);
    let view = open(&**b, "https://links.example/");
    let lines: Vec<&str> = view.text.lines().collect();
    assert_eq!(lines.len(), 801);
    assert_eq!(lines[800], "... 312 more lines. Use find or show=controls.");
    None
}

// T-WEB-16-3
fn readable<B: Bench + 'static>(b: &Arc<B>) -> Option<&'static str> {
    let doc = Doc::new("Cart")
        .button("Load", None)
        .readable("Total: 42.00");
    b.serve_doc("https://cart.example/", doc);
    let view = open(&**b, "https://cart.example/");
    assert_eq!(view.text, "- button \"Load\" [ref=e1]\n");
    let out = page_read(b, &[("page", "p1"), ("show", "text"), ("find", "total")]);
    let body: Vec<&str> = out
        .lines()
        .skip(2)
        .take_while(|l| !l.starts_with("Open pages"))
        .collect();
    assert_eq!(body, ["Total: 42.00"], "{out}");
    None
}

// T-WEB-24-1
fn console<B: Bench + 'static>(b: &Arc<B>) -> Option<&'static str> {
    let mut doc = Doc::new("Noisy");
    for n in 1..=80 {
        doc = doc.logs("log", &format!("m{n}"));
    }
    b.serve_doc("https://noisy.example/", doc);
    open(&**b, "https://noisy.example/");
    let out = page_read(b, &[("page", "p1"), ("show", "console")]);
    let messages: Vec<&str> = out.lines().filter(|l| l.starts_with("log: ")).collect();
    assert_eq!(messages.first(), Some(&"log: m31"), "{out}");
    assert_eq!(messages.last(), Some(&"log: m80"));
    assert_eq!(messages.len(), 50);
    assert!(out.lines().any(|l| l == "Older messages were dropped."));
    None
}
