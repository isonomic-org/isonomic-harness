// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The UI components an app offers a session, and the rules the harness
//! uses to pick one for a turn (`docs/components.md`).
//!
//! An app says at creation which show components (display widgets) and
//! which ask components (ask widgets) it can draw, and may send the text
//! that tells the model when to use each. The session offers the model a
//! component only when both the preset and the app have it. Whatever the
//! model then does, a turn shows at most [`SHOWS_PER_TURN`] components and
//! asks at most [`ASKS_PER_TURN`] times.

use crate::{ask, display};
use serde::{Deserialize, Serialize};

/// The most show components a session offers.
pub const MAX_SHOWS: usize = crate::offer::MAX_DISPLAY_TOOLS;
/// The most ask components a session offers.
pub const MAX_ASKS: usize = 5;
/// The most show components one turn draws; a further display call is
/// shown as its fallback text.
pub const SHOWS_PER_TURN: usize = 3;
/// The most asks one turn puts to the person; a further ask call is
/// refused, and the model asks in words.
pub const ASKS_PER_TURN: usize = 2;
/// The largest catalog text, in bytes.
pub const CATALOG_MAX: usize = 4096;

/// The error code of a display call over the turn's limit.
pub const DISPLAY_LIMIT: &str = "display.limit";
/// The error code of an ask call over the turn's limit.
pub const ASK_LIMIT: &str = "ask.limit";
/// Every error code of this module.
pub const CODES: &[&str] = &[DISPLAY_LIMIT, ASK_LIMIT];
/// What the model is told for a display call over the turn's limit.
pub const SHOWN_AS_TEXT_LIMIT: &str =
    "This turn already shows 3 components, so this one is shown as its text. \
     Say the rest in words.";
/// What the model is told for a display call over the turn's limit that
/// has no `fallback_text` to show in its place.
pub const NOT_SHOWN_LIMIT: &str =
    "This turn already shows 3 components, and this call has no fallback_text, \
     so nothing of it is shown. Say it in words.";
/// What the model is told when an ask cannot be put to the person.
pub const ASK_IN_WORDS: &str = "Ask in words instead.";

/// The components an app offers a session (`components` on
/// `session.start`). Each list holds names of known specs, in no
/// particular order; the preset's order is the one offered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Components {
    /// Show components: display widget names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub show: Vec<String>,
    /// Ask components: ask widget names. `ask_user` is not one: it is an
    /// engine tool the preset lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ask: Vec<String>,
    /// The text that tells the model when to use each component, a section
    /// of the system text while the session offers one. At most
    /// [`CATALOG_MAX`] bytes, from a first-party app only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
    /// The app draws one approval over several calls of a step (the
    /// confirmation card): such calls are then asked once, as a batch.
    #[serde(default, skip_serializing_if = "crate::error::is_false")]
    pub batch: bool,
}

impl Components {
    /// Why the set cannot be taken, if it cannot: a name that is not a
    /// known show or ask component, a name listed twice, more than
    /// [`MAX_SHOWS`] core shows or [`MAX_ASKS`] core asks (the widget tier
    /// does not count), or a catalog that is
    /// blank, longer than [`CATALOG_MAX`] bytes or not plain text.
    pub fn check(&self) -> Result<(), String> {
        for (i, name) in self.show.iter().enumerate() {
            if display::display_spec(name).is_none() {
                return Err(format!(
                    "show[{i}]: \"{}\" is not a show component.",
                    quoted(name)
                ));
            }
            if self.show[..i].contains(name) {
                return Err(format!("show[{i}]: \"{name}\" is listed twice."));
            }
        }
        for (i, name) in self.ask.iter().enumerate() {
            if ask::ask_spec(name).is_none() {
                return Err(format!(
                    "ask[{i}]: \"{}\" is not an ask component.",
                    quoted(name)
                ));
            }
            if self.ask[..i].contains(name) {
                return Err(format!("ask[{i}]: \"{name}\" is listed twice."));
            }
        }
        let core_shows = (self.show.iter())
            .filter(|n| display::display_spec(n).is_some_and(|s| s.tier == display::Tier::Core))
            .count();
        let core_asks = (self.ask.iter())
            .filter(|n| ask::ask_spec(n).is_some_and(|s| s.tier == display::Tier::Core))
            .count();
        if core_shows > MAX_SHOWS {
            return Err(format!(
                "A session offers at most {MAX_SHOWS} show components."
            ));
        }
        if core_asks > MAX_ASKS {
            return Err(format!(
                "A session offers at most {MAX_ASKS} ask components."
            ));
        }
        if let Some(text) = &self.catalog {
            if text.trim().is_empty() {
                return Err("The catalog is blank.".into());
            }
            if text.len() > CATALOG_MAX {
                return Err(format!(
                    "The catalog takes {} bytes, more than the {CATALOG_MAX} allowed.",
                    text.len()
                ));
            }
            if text
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
            {
                return Err("The catalog holds a control character.".into());
            }
        }
        Ok(())
    }

    /// The catalog as it goes into the system text: trimmed.
    pub fn catalog_text(&self) -> Option<&str> {
        self.catalog
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
    }
}

/// At most 40 characters of a name, for a refusal.
fn quoted(name: &str) -> String {
    name.chars().take(40).collect()
}

/// Of the names a preset lists, the ones a session offers: all of them
/// when the app sent no set, else those the app's set also has. The
/// preset's order is kept.
pub fn offered(preset: &[String], app: Option<&[String]>) -> Vec<String> {
    let keep = |n: &&String| app.is_none_or(|a| a.contains(n));
    preset.iter().filter(keep).cloned().collect()
}

/// A component kind the model calls for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A display call: drawn under the reply, the turn goes on.
    Show,
    /// An ask call: a card the person answers.
    Ask,
}

/// What a turn has used so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurnUse {
    /// Display calls drawn, as the component or as its text. A call sent
    /// back for a retry is not one.
    pub shows: usize,
    /// Ask calls that reached the app, answered or not: every ask call
    /// but those the loop refused or denied before sending it.
    pub asks: usize,
}

/// Whether a call may go on, or what it gets instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The call goes on: validated, then shown or put to the person.
    Go,
    /// Over the turn's limit: the call ends with this error code and
    /// message. A display call is still shown, as its fallback text, when
    /// it has one ([`has_fallback_text`]); without one it ends with
    /// [`NOT_SHOWN_LIMIT`] instead and nothing is drawn.
    Limit {
        /// [`DISPLAY_LIMIT`] or [`ASK_LIMIT`].
        code: &'static str,
        /// What the model is told.
        message: String,
    },
}

/// Whether a display call's input has a `fallback_text` the kit can show
/// in the component's place: a string that is not blank.
pub fn has_fallback_text(input: &crate::value::Value) -> bool {
    input
        .get("fallback_text")
        .and_then(crate::value::Value::as_str)
        .is_some_and(|t| !t.trim().is_empty())
}

/// The turn rule: a display call goes on while the turn has shown fewer
/// than [`SHOWS_PER_TURN`], an ask call while it has asked fewer than
/// [`ASKS_PER_TURN`] times.
pub fn pick(kind: Kind, used: TurnUse) -> Pick {
    pick_within(kind, used, TurnLimits::default())
}

/// How many shows and asks one turn may have: at most [`SHOWS_PER_TURN`]
/// and [`ASKS_PER_TURN`], fewer when a preset tightens them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnLimits {
    /// Display calls drawn.
    pub shows: usize,
    /// Ask calls that reached the app.
    pub asks: usize,
}

impl Default for TurnLimits {
    fn default() -> Self {
        Self {
            shows: SHOWS_PER_TURN,
            asks: ASKS_PER_TURN,
        }
    }
}

impl TurnLimits {
    /// The harness's limits, tightened by a preset's: a limit given is
    /// kept only where it is lower, and is at least 1.
    pub fn tightened(shows: Option<usize>, asks: Option<usize>) -> Self {
        let d = Self::default();
        let keep = |own: Option<usize>, most: usize| own.map_or(most, |n| n.clamp(1, most));
        Self {
            shows: keep(shows, d.shows),
            asks: keep(asks, d.asks),
        }
    }
}

/// [`pick`], within `limits`.
pub fn pick_within(kind: Kind, used: TurnUse, limits: TurnLimits) -> Pick {
    match kind {
        Kind::Show if used.shows >= limits.shows => Pick::Limit {
            code: DISPLAY_LIMIT,
            message: shown_as_text(limits.shows),
        },
        Kind::Ask if used.asks >= limits.asks => Pick::Limit {
            code: ASK_LIMIT,
            message: ASK_IN_WORDS.into(),
        },
        _ => Pick::Go,
    }
}

fn components(n: usize) -> String {
    match n {
        1 => "1 component".into(),
        n => format!("{n} components"),
    }
}

/// What the model is told for a display call over a limit of `n`:
/// [`SHOWN_AS_TEXT_LIMIT`] for 3.
pub fn shown_as_text(n: usize) -> String {
    format!(
        "This turn already shows {}, so this one is shown as its text. Say the rest in words.",
        components(n)
    )
}

/// What the model is told for a display call over a limit of `n` that has
/// no `fallback_text`: [`NOT_SHOWN_LIMIT`] for 3.
pub fn not_shown(n: usize) -> String {
    format!(
        "This turn already shows {}, and this call has no fallback_text, so nothing of it \
         is shown. Say it in words.",
        components(n)
    )
}

#[cfg(test)]
#[path = "components_tests.rs"]
mod tests;
