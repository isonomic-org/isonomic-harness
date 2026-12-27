// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Page text: one line per element, written from the nodes a backend
//! hands over, and the views `page_read` cuts from it.

use super::decode::Node;
use super::{MAX_LINES, MAX_NAME, MAX_OPTIONS, MAX_VALUE};
use crate::web::parts::clip;

/// The longest option label shown.
const OPTION_BYTES: usize = 40;
/// The longest words a sentence repeats.
pub(crate) const WORDS_BYTES: usize = 80;

/// The states shown, in the order a line shows them.
const STATES: [&str; 6] = [
    "checked", "disabled", "expanded", "selected", "required", "active",
];

/// Line breaks and tabs as one space, double quotes as single ones.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars() {
        if matches!(c, '\n' | '\r' | '\t') {
            if !gap {
                out.push(' ');
            }
            gap = true;
            continue;
        }
        gap = false;
        out.push(if c == '"' { '\'' } else { c });
    }
    out
}

fn line(n: &Node) -> String {
    let mut out = "  ".repeat(usize::from(n.depth));
    out.push_str("- ");
    out.push_str(&n.role);
    let name = clip(&clean(&n.name), MAX_NAME);
    if n.role == "frame" {
        if !name.is_empty() && !n.hidden_frame {
            out.push_str(&format!(" \"{name}\""));
        }
        if let Some(site) = &n.site {
            out.push_str(&format!(" ({})", clean(site)));
        }
        if n.hidden_frame {
            out.push_str(" not shown");
        }
        return out;
    }
    if n.role == "text" {
        out.push_str(": ");
        out.push_str(&name);
        return out;
    }
    if !name.is_empty() {
        out.push_str(&format!(" \"{name}\""));
    }
    if let (Some(v), false) = (&n.value, n.secret) {
        out.push_str(&format!(" = \"{}\"", clip(&clean(v), MAX_VALUE)));
    }
    if !n.options.is_empty() {
        let shown: Vec<String> = n
            .options
            .iter()
            .take(MAX_OPTIONS)
            .map(|o| clip(&clean(o), OPTION_BYTES))
            .collect();
        out.push_str(" options: ");
        out.push_str(&shown.join(" | "));
        if n.options.len() > MAX_OPTIONS {
            out.push_str(&format!(" | and {} more", n.options.len() - MAX_OPTIONS));
        }
    }
    if let (Some(level), "heading") = (n.level, n.role.as_str()) {
        out.push_str(&format!(" [level={level}]"));
    }
    if n.secret {
        out.push_str(" [secret]");
    }
    for state in STATES {
        if n.states.iter().any(|s| s == state) {
            out.push_str(&format!(" [{state}]"));
        }
    }
    if let Some(id) = n.id {
        out.push_str(&format!(" [ref=e{id}]"));
    }
    out
}

/// The page text for these nodes: one line each, indented two spaces per
/// level; at most [`MAX_LINES`] lines, then a line counting the rest; a
/// hidden frame's children dropped. Ends with a newline when it has a
/// line; no node gives the empty text.
pub fn render(nodes: &[Node]) -> String {
    let mut lines = Vec::new();
    let mut skip_below: Option<u8> = None;
    for n in nodes {
        if let Some(d) = skip_below {
            if n.depth > d {
                continue;
            }
            skip_below = None;
        }
        if n.role == "frame" && n.hidden_frame {
            skip_below = Some(n.depth);
        }
        lines.push(line(n));
    }
    let more = lines.len().saturating_sub(MAX_LINES);
    lines.truncate(MAX_LINES);
    if more > 0 {
        lines.push(format!("... {more} more lines. Use find or show=controls."));
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Whether a page line is a heading's.
pub(crate) fn is_heading(line: &str) -> bool {
    line.trim_start().starts_with("- heading")
}

/// Only heading lines and lines with a ref, indented two spaces at most.
pub fn controls(text: &str) -> String {
    let mut out = String::new();
    for l in text.lines() {
        if !is_heading(l) && !l.contains(" [ref=e") {
            continue;
        }
        let body = l.trim_start();
        let indent = (l.len() - body.len()).min(2);
        out.push_str(&" ".repeat(indent));
        out.push_str(body);
        out.push('\n');
    }
    out
}

/// The lines containing `find` without regard to case, in order; when
/// none does, the sentence that says so.
pub fn find(text: &str, find: &str) -> String {
    let wanted = find.to_lowercase();
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| l.to_lowercase().contains(&wanted))
        .collect();
    match kept.is_empty() {
        true => format!(
            "Nothing on the page contains \"{}\".\n",
            clip(find, WORDS_BYTES)
        ),
        false => kept.join("\n") + "\n",
    }
}

/// What `page_read` shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// The page text.
    Page,
    /// Headings and what can be acted on.
    Controls,
    /// The readable text.
    Text,
    /// The console.
    Console,
}

impl Show {
    /// By name, trimmed; an empty name is `Page`. `Err` holds the
    /// `tool.input` text.
    pub fn named(name: &str) -> Result<Show, String> {
        match name.trim() {
            "" | "page" => Ok(Show::Page),
            "controls" => Ok(Show::Controls),
            "text" => Ok(Show::Text),
            "console" => Ok(Show::Console),
            _ => Err("show is page, controls, text or console.".into()),
        }
    }

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Show::Page => "page",
            Show::Controls => "controls",
            Show::Text => "text",
            Show::Console => "console",
        }
    }
}
