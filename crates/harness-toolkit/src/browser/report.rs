// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sentences of the browser kit: what an action did, what a page did
//! that was refused, what a call is doing, and a console.

use super::text::WORDS_BYTES;
use super::{Action, ConsoleLine, PageEvent};
use crate::web::parts::clip;
use crate::web::secret::hide_credentials;

/// The most event sentences a result holds.
const MAX_EVENTS: usize = 3;
/// The longest label an activity line names.
const LABEL_BYTES: usize = 80;

/// What an action did to the page itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// It led to another address.
    Went {
        /// The address now.
        address: String,
    },
    /// The page text changed.
    Changed,
    /// Nothing changed.
    Nothing,
    /// A wait ended.
    Waited {
        /// The words waited on; empty for settling.
        words: String,
        /// It waited for the words to go.
        gone: bool,
        /// Its condition held.
        met: bool,
        /// The bound, in seconds.
        seconds: u64,
    },
    /// A dialog was answered.
    Answered {
        /// Yes or no.
        accepted: bool,
        /// The dialog's text.
        text: String,
    },
}

fn change_sentence(change: &Change) -> String {
    match change {
        Change::Went { address } => format!("Went to {}.", hide_credentials(address)),
        Change::Changed => "The page changed.".into(),
        Change::Nothing => "Nothing changed.".into(),
        Change::Waited {
            words,
            gone,
            met,
            seconds,
        } => {
            let w = clip(words, WORDS_BYTES);
            match (w.is_empty(), gone, met) {
                (true, _, true) => "The page settled.".into(),
                (true, _, false) => format!("The page was still loading after {seconds} s."),
                (false, false, true) => format!("\"{w}\" appeared."),
                (false, false, false) => format!("\"{w}\" did not appear in {seconds} s."),
                (false, true, true) => format!("\"{w}\" is gone."),
                (false, true, false) => format!("\"{w}\" was still there after {seconds} s."),
            }
        }
        Change::Answered { accepted, text } => {
            let how = if *accepted { "Accepted" } else { "Dismissed" };
            format!("{how} the dialog \"{text}\".")
        }
    }
}

/// `Acted.changed`: the sentence for `change`, then the sentences for
/// `events`. Every backend calls this.
pub fn changed(change: &Change, events: &[PageEvent]) -> String {
    let mut out = change_sentence(change);
    let more = event_sentences(events);
    if !more.is_empty() {
        out.push(' ');
        out.push_str(&more);
    }
    out
}

fn event_sentence(e: &PageEvent) -> String {
    match e {
        PageEvent::Message { text } => {
            // A message that ends a sentence itself gets no second stop.
            let stop = if text.ends_with(['.', '!', '?']) {
                ""
            } else {
                "."
            };
            format!("The page showed a message: \"{text}\"{stop}")
        }
        PageEvent::Download {
            name,
            kind,
            address,
        } => format!(
            "The page tried to download {} ({kind}) from {}; it was not saved.",
            clip(name, 120),
            hide_credentials(address)
        ),
        PageEvent::HandOff { scheme } => {
            format!("The page tried to open an application ({scheme}); that was refused.")
        }
        PageEvent::Opened { page } => format!("The page opened {page}."),
        PageEvent::OpenRefused => {
            "The page tried to open another page; three are already open.".into()
        }
        PageEvent::Permission { what } => format!("The page asked for {what}; it was refused."),
        PageEvent::Chooser => "The page tried to choose a file; that was refused.".into(),
        PageEvent::Dismissed { count: 1 } => "1 dialog was dismissed unanswered.".into(),
        PageEvent::Dismissed { count } => format!("{count} dialogs were dismissed unanswered."),
    }
}

/// The sentences for `events` alone, in order: at most three, then a
/// count of the rest.
pub fn event_sentences(events: &[PageEvent]) -> String {
    let mut said: Vec<String> = events.iter().take(MAX_EVENTS).map(event_sentence).collect();
    if events.len() > MAX_EVENTS {
        said.push(format!(
            "and {} more refused requests.",
            events.len() - MAX_EVENTS
        ));
    }
    said.join(" ")
}

/// The activity line of a call: what it is doing, on which site. `label`
/// is `Target.label`; for `page_read` the label `console` names the
/// console view. Typed text, keys and answers are never in it.
pub fn activity(tool: &str, action: Option<Action>, label: &str, site: &str) -> String {
    let l = clip(label, LABEL_BYTES);
    match (tool, action) {
        ("page_open", _) => format!("Opening {site}"),
        ("page_read", _) if label == "console" => format!("Reading the console of {site}"),
        ("page_read", _) => format!("Reading {site}"),
        ("page_close", _) => format!("Closing a page on {site}"),
        (_, Some(a)) => match a {
            Action::Click => format!("Clicking {l} on {site}"),
            Action::Type => {
                let named = l.split_once(' ').map_or(l.as_str(), |(_, n)| n);
                format!("Typing into {named} on {site}")
            }
            Action::Select => format!("Choosing in {l} on {site}"),
            Action::Submit => format!("Submitting {l} on {site}"),
            Action::Press => format!("Pressing a key on {site}"),
            Action::Hover => format!("Pointing at {l} on {site}"),
            Action::Scroll => format!("Scrolling {site}"),
            Action::Back => format!("Going back on {site}"),
            Action::Wait => format!("Waiting on {site}"),
            Action::Accept | Action::Dismiss => format!("Answering a dialog on {site}"),
        },
        _ => format!("Working on {site}"),
    }
}

fn counted(n: usize, one: &str, many: &str) -> Option<String> {
    match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    }
}

/// `Console of p1: 3 errors, 1 warning, 12 others.`, a zero part left
/// out.
pub fn console_summary(page: &str, lines: &[ConsoleLine]) -> String {
    let of = |level: &str| lines.iter().filter(|l| l.level == level).count();
    let (errors, warnings) = (of("error"), of("warning"));
    let others = lines.len() - errors - warnings;
    let parts: Vec<String> = [
        counted(errors, "error", "errors"),
        counted(warnings, "warning", "warnings"),
        counted(others, "other", "others"),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!("Console of {page}: {}.", parts.join(", "))
}

/// One console line: `error: text (script.js:12)`.
pub fn console_line(line: &ConsoleLine) -> String {
    match line.at.is_empty() {
        true => format!("{}: {}", line.level, line.text),
        false => format!("{}: {} ({})", line.level, line.text, line.at),
    }
}
