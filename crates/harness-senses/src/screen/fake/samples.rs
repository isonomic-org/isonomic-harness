// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Twelve sample windows of the kinds a person reads at work, from one
//! element to five thousand, for the part's size budget.

use super::{ScriptedDesktop, Win};
use crate::screen::AppRef;

fn app(id: &str, name: &str) -> AppRef {
    AppRef {
        id: format!("org.example.{id}"),
        name: name.into(),
    }
}

/// A window whose lines are made by `line` for `0..n`.
fn made(id: &str, name: &str, title: &str, n: usize, line: impl Fn(usize) -> String) -> Win {
    let mut w = Win::new(app(id, name), title, &[]);
    w.lines = (0..n).map(line).collect();
    w
}

impl ScriptedDesktop {
    /// Twelve windows: a text editor, a mail list, a table of 2,000 cells,
    /// a web article, a terminal, a chat, a form with a secure field, a
    /// code editor, a calendar, a settings pane, a window with one element
    /// and a window of 5,000 elements.
    pub fn samples() -> Vec<Win> {
        let mut editor = made("editor", "Editor", "plan.md", 60, |i| {
            format!("text \"Step {i}: write down what the team agreed on this week\"")
        });
        editor.selection = Some("Step 30: write down".into());
        let mut form = made("forms", "Forms", "Sign in", 8, |i| {
            format!("textbox \"Field {i}\" = \"value {i}\"")
        });
        form.lines
            .push("textbox \"Password\" = \"hunter22\" (secure)".into());
        vec![
            editor,
            made("mail", "Mail", "Inbox", 200, |i| {
                format!("row \"From person {i}: about the meeting on day {i}\"")
            }),
            made("sheet", "Sheet", "Budget", 2_000, |i| {
                format!("cell \"R{}C{}\" = \"{}\"", i / 20, i % 20, i * 37)
            }),
            made("browser", "Browser", "An article", 120, |i| {
                format!("text \"Paragraph {i} of a long article about rivers and towns.\"")
            }),
            made("terminal", "Terminal", "shell", 300, |i| {
                format!("text \"$ build step {i} finished in {} ms\"", i * 3)
            }),
            made("chat", "Chat", "Team", 150, |i| {
                format!("row \"Person {}: see you at {}\"", i % 7, i % 12)
            }),
            form,
            made("code", "Code", "main.rs", 400, |i| {
                format!("text \"    let value_{i} = compute({i});\"")
            }),
            made("calendar", "Calendar", "This week", 35, |i| {
                format!("button \"Day {} at {}:00 meeting\"", i / 5, 9 + i % 5)
            }),
            made("settings", "Settings", "General", 40, |i| {
                format!("checkbox \"Option {i}\" (checked)")
            }),
            made("clock", "Clock", "Clock", 1, |_| "text \"09:41\"".into()),
            made("big", "Big", "Everything", 5_000, |i| {
                format!("button \"Item {i}\"")
            }),
        ]
    }
}
