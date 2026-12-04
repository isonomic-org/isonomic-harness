// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The knowledge base contract: what every [`KnowledgeBase`] must do.
//! [`MemoryKb`] passes it; the engine's service runs the same suite. A
//! service gives the suite a [`Bench`] to put documents with, as the
//! person would.

use super::{codes, DocWrite, KbResult, KnowledgeBase, MemoryKb};
use crate::files::contract::wait;
use harness_core::{AppId, CallId, SessionId};

/// What the suite needs beside the service.
pub trait Bench: KnowledgeBase {
    /// Put a document for `owner` from outside the tools; it gets a new
    /// version if it exists.
    fn put(&self, owner: &str, doc: &str, title: &str, markdown: &str);
}

impl Bench for MemoryKb {
    fn put(&self, owner: &str, doc: &str, title: &str, markdown: &str) {
        MemoryKb::put(self, owner, doc, title, markdown);
    }
}

fn owner(app: &str) -> AppId {
    AppId::from(app)
}

fn write(doc: Option<&str>, title: Option<&str>, markdown: &str, base: Option<u64>) -> DocWrite {
    DocWrite {
        session: SessionId::from("s1"),
        call: CallId::from("cal_0001"),
        doc: doc.map(Into::into),
        title: title.map(Into::into),
        markdown: markdown.into(),
        base_version: base,
    }
}

fn err<T: std::fmt::Debug>(r: KbResult<T>) -> String {
    r.expect_err("the service must refuse this").code
}

/// The whole suite. `make` gives an empty bench each time.
pub fn run<B: Bench>(make: impl Fn() -> B) {
    documents_are_per_owner(&make);
    a_create_starts_at_version_one(&make);
    an_update_names_the_version_it_was_written_over(&make);
    search_matches_every_word_up_to_the_limit(&make);
}

fn documents_are_per_owner<B: Bench>(make: &impl Fn() -> B) {
    let b = make();
    b.put("other", "secret", "Salaries", "Private salaries");
    let chat = owner("chat");
    assert_eq!(err(wait(b.read(&chat, "secret"))), codes::NOT_FOUND);
    let hits = wait(b.search(&chat, "salaries", 10)).unwrap_or_default();
    assert!(hits.is_empty(), "another owner's document was found");
    let over = write(Some("secret"), None, "gone", Some(1));
    assert_eq!(err(wait(b.write(&chat, over))), codes::NOT_FOUND);
    let kept = wait(b.read(&owner("other"), "secret")).expect("the owner reads it");
    assert!(kept.markdown.contains("Private salaries"));
}

fn a_create_starts_at_version_one<B: Bench>(make: &impl Fn() -> B) {
    let b = make();
    let chat = owner("chat");
    let text = "# Plan\n\nShip the **beta** on Friday.\n";
    let made = wait(b.write(&chat, write(None, Some("Plan"), text, None))).expect("create");
    assert!(made.created);
    assert_eq!(made.version, 1);
    assert_eq!(made.title, "Plan");
    let read = wait(b.read(&chat, &made.doc)).expect("read back");
    assert_eq!((read.version, read.title.as_str()), (1, "Plan"));
    assert!(read.markdown.contains("Ship the **beta** on Friday."));
    let again = wait(b.write(&chat, write(None, Some("Plan"), text, None))).expect("create");
    assert_ne!(again.doc, made.doc, "a create never replaces a document");
    let untitled = write(None, None, text, None);
    assert_eq!(err(wait(b.write(&chat, untitled))), codes::INPUT);
}

fn an_update_names_the_version_it_was_written_over<B: Bench>(make: &impl Fn() -> B) {
    let b = make();
    let chat = owner("chat");
    b.put("chat", "notes", "Notes", "first");
    let v = wait(b.read(&chat, "notes")).expect("read").version;
    let blind = write(Some("notes"), None, "blind", None);
    assert_eq!(err(wait(b.write(&chat, blind))), codes::INPUT);
    let made = wait(b.write(&chat, write(Some("notes"), None, "second", Some(v))))
        .expect("update over the version read");
    assert!(!made.created);
    assert!(made.version > v);
    assert_eq!(made.title, "Notes", "no title keeps the title");
    // The person edits; the model's write over the old version is refused.
    b.put("chat", "notes", "Notes", "the person's words");
    let stale = write(Some("notes"), Some("Mine"), "third", Some(made.version));
    assert_eq!(err(wait(b.write(&chat, stale))), codes::CONFLICT);
    let now = wait(b.read(&chat, "notes")).expect("read");
    assert!(now.markdown.contains("the person's words"));
    assert_eq!(now.title, "Notes");
    let retitled = write(Some("notes"), Some("Mine"), "fourth", Some(now.version));
    let made = wait(b.write(&chat, retitled)).expect("update");
    assert_eq!(made.title, "Mine");
}

fn search_matches_every_word_up_to_the_limit<B: Bench>(make: &impl Fn() -> B) {
    let b = make();
    let chat = owner("chat");
    b.put("chat", "a", "Lisbon trip", "Flights to Lisbon in May.");
    b.put("chat", "b", "Porto trip", "Trains from Lisbon to Porto.");
    b.put("chat", "c", "Budget", "Rent and food.");
    let hits = wait(b.search(&chat, "LISBON trip", 10)).expect("search");
    let mut ids: Vec<&str> = hits.iter().map(|h| h.doc.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["a", "b"], "every word must match, in any case");
    let one = wait(b.search(&chat, "lisbon", 1)).expect("search");
    assert_eq!(one.len(), 1);
    b.put("chat", "c", "Budget", "Rent, food and a Lisbon hotel.");
    let hit = wait(b.search(&chat, "hotel", 10)).expect("search");
    assert_eq!(hit.len(), 1);
    assert_eq!(hit[0].version, 2, "a hit carries the current version");
    assert!(hit[0].snippet.to_lowercase().contains("hotel"));
}
