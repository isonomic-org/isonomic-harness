// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The windows that are never read (rule LIV-06): the defaults, the
//! person's own list of app identifiers and title words, and private
//! windows.

use crate::screen::lists::{listed, EXCLUDED_BY_DEFAULT};
use crate::SenseError;
use harness_core::kits::computer_errors::{BAD_INPUT, EXCLUSIONS_FULL};

/// The most entries the person's list holds.
pub const MAX_EXCLUSIONS: usize = 100;
/// What starts an entry that matches window titles.
pub const TITLE_PREFIX: &str = "title:";
/// The fewest characters of a title entry.
pub const TITLE_MIN_CHARS: usize = 3;
/// The most characters of an app identifier.
const APP_MAX_CHARS: usize = 255;

/// One entry of the person's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exclusion {
    /// An app identifier, lower case.
    App(String),
    /// Text matched anywhere in a window title, lower case.
    Title(String),
}

impl Exclusion {
    /// The entry as the person's list writes it.
    pub fn as_entry(&self) -> String {
        match self {
            Exclusion::App(id) => id.clone(),
            Exclusion::Title(t) => format!("{TITLE_PREFIX}{t}"),
        }
    }
}

/// Parse `com.example.app` or `title:bank`. Fails with `computer.bad_input`.
pub fn parse_exclusion(entry: &str) -> Result<Exclusion, SenseError> {
    let entry = entry.trim();
    if let Some(title) = entry.strip_prefix(TITLE_PREFIX) {
        let title = title.trim().to_lowercase();
        if title.chars().count() < TITLE_MIN_CHARS {
            let m =
                format!("A title entry has at least {TITLE_MIN_CHARS} characters after title:.");
            return Err(SenseError::new(BAD_INPUT, m));
        }
        return Ok(Exclusion::Title(title));
    }
    let n = entry.chars().count();
    if n == 0 || n > APP_MAX_CHARS || entry.chars().any(char::is_whitespace) {
        let m = "An entry is an app identifier of 1 to 255 characters with no space, or title: and a word.";
        return Err(SenseError::new(BAD_INPUT, m));
    }
    Ok(Exclusion::App(entry.to_lowercase()))
}

/// Whether a window is never read: a default (by `bundle`), a person's
/// entry, or a private window.
pub fn is_excluded(bundle: &str, title: &str, private: bool, person: &[Exclusion]) -> bool {
    if private || listed(EXCLUDED_BY_DEFAULT, bundle) {
        return true;
    }
    let title = title.to_lowercase();
    person.iter().any(|e| match e {
        Exclusion::App(id) => id.eq_ignore_ascii_case(bundle),
        Exclusion::Title(t) => title.contains(t.as_str()),
    })
}

/// Add an entry. `Ok(false)` when it was already there. Fails with
/// `computer.exclusions_full` at [`MAX_EXCLUSIONS`]; the list is unchanged.
pub fn add_exclusion(list: &mut Vec<Exclusion>, entry: Exclusion) -> Result<bool, SenseError> {
    if list.contains(&entry) {
        return Ok(false);
    }
    if list.len() >= MAX_EXCLUSIONS {
        let m = format!("The list of apps never read holds at most {MAX_EXCLUSIONS} entries.");
        return Err(SenseError::new(EXCLUSIONS_FULL, m));
    }
    list.push(entry);
    Ok(true)
}
