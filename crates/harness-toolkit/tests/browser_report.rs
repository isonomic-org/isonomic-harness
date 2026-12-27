// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The change report and the kit's sentences: new lines under their
//! context, a short report when nothing changed, the console summary,
//! the activity line and the count of refused requests.

mod browser_common;

use browser_common::{code_of, text, world};
use harness_toolkit::browser::diff::new_lines;
use harness_toolkit::browser::report::{activity, console_summary, event_sentences};
use harness_toolkit::browser::{Action, ConsoleLine, Doc, PageEvent};

// T-WEB-19-1
#[test]
fn new_lines_are_marked_and_old_ones_left_out() {
    let before = "- heading \"Menu\"\n- button \"Open\" [ref=e1]\n";
    let after = "- heading \"Menu\"\n- button \"Open\" [ref=e1]\n- link \"Profile\" [ref=e2]\n- link \"Sign out\" [ref=e3]\n";
    let diff = new_lines(before, after, 2048, 40);
    assert_eq!(
        diff.lines,
        [
            "- heading \"Menu\"",
            "+ - link \"Profile\" [ref=e2]",
            "+ - link \"Sign out\" [ref=e3]"
        ]
    );
    assert_eq!(diff.more, 0);
    // Past the limits the rest is counted.
    let many: String = (0..60)
        .map(|n| format!("- link \"L{n}\" [ref=e{n}]\n"))
        .collect();
    let cut = new_lines("", &many, 2048, 40);
    assert_eq!(cut.lines.len(), 40);
    assert_eq!(cut.more, 20);
}

// T-WEB-19-2
#[test]
fn an_action_that_changes_nothing_is_short() {
    let w = world();
    let mut doc = Doc::new("Quiet").button("Nothing", None);
    for n in 0..40 {
        doc = doc.text(&format!("Paragraph {n} of a page that stays as it is."));
    }
    w.surface.serve("https://quiet.example/", doc);
    assert_eq!(
        code_of(&w.run("page_open", &[("url", "https://quiet.example/")], "o")),
        None
    );
    let done = w.run(
        "page_act",
        &[("page", "p1"), ("ref", "e1"), ("action", "click")],
        "a",
    );
    let out = text(&done);
    assert!(out.starts_with("Nothing changed."), "{out}");
    assert!(!out.lines().any(|l| l.starts_with('+')));
    assert!(out.len() < 400, "{} bytes", out.len());
}

fn line(level: &'static str) -> ConsoleLine {
    ConsoleLine {
        level,
        text: "m".into(),
        at: String::new(),
    }
}

// T-WEB-24-2
#[test]
fn console_summary_counts_levels() {
    let mut lines = vec![line("error"), line("error"), line("error"), line("warning")];
    lines.extend((0..12).map(|_| line("log")));
    assert_eq!(
        console_summary("p1", &lines),
        "Console of p1: 3 errors, 1 warning, 12 others."
    );
    assert_eq!(
        console_summary("p1", &[line("error")]),
        "Console of p1: 1 error."
    );
}

// T-WEB-25-1
#[test]
fn activity_line_never_holds_typed_text() {
    let line = activity(
        "page_act",
        Some(Action::Type),
        "textbox \"Email\"",
        "example.org",
    );
    assert_eq!(line, "Typing into \"Email\" on example.org");
    assert!(!line.contains("secret words"));
    assert_eq!(
        activity(
            "page_act",
            Some(Action::Click),
            "button \"Pay\"",
            "shop.example"
        ),
        "Clicking button \"Pay\" on shop.example"
    );
    assert_eq!(
        activity("page_open", None, "", "shop.example"),
        "Opening shop.example"
    );
}

// T-WEB-26-3
#[test]
fn at_most_three_refusal_sentences() {
    let events: Vec<PageEvent> = (0..7)
        .map(|n| PageEvent::Download {
            name: format!("f{n}.zip"),
            kind: "application/zip".into(),
            address: format!("https://files.example/f{n}.zip"),
        })
        .collect();
    let said = event_sentences(&events);
    assert_eq!(said.matches("The page tried to download").count(), 3);
    assert!(said.ends_with(" and 4 more refused requests."), "{said}");
}
