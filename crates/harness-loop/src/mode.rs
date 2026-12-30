// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plan mode: what a session lets the model do. The mode in force is the
//! last `session.status` of the log that names one; a change applies from
//! the next step.

use crate::machine::Session;
use crate::notice::{Notice, PLAN_MODE_OFF, PLAN_MODE_ON};
use harness_core::{Answer, Choice, Event, Mode, SessionEvent, SessionStatus, Status};
use harness_tools::QuestionSpec;

/// The question of a plan review.
pub const REVIEW_PROMPT: &str = "Review the plan";
/// The review's first choice.
pub const REVIEW_APPROVE: &str = "Approve";
/// The review's second choice.
pub const REVIEW_KEEP: &str = "Keep planning";
/// The most characters of the person's words on a review.
pub const REVIEW_TEXT_MAX: usize = 1000;
/// The `plan` result when the person approves.
pub const PLAN_APPROVED: &str =
    "Plan approved. Plan mode is off; carry it out from your next step.";
/// The `plan` result when the person closes the review.
pub const PLAN_CLOSED: &str = "The person closed the review. Plan mode stays on.";

/// The `plan` result for a review answer: approve, changes, or closed.
pub fn review_result(answer: &Answer) -> (String, bool) {
    if answer.skipped {
        return (PLAN_CLOSED.to_owned(), false);
    }
    if answer.selected.iter().any(|s| s == "1") {
        return (PLAN_APPROVED.to_owned(), true);
    }
    let said = answer.text.as_deref().map(str::trim).unwrap_or_default();
    let said: String = said.chars().take(REVIEW_TEXT_MAX).collect();
    match said.is_empty() {
        true => ("The person wants changes.".to_owned(), false),
        false => (format!("The person wants changes: {said}"), false),
    }
}

/// The review question.
pub(crate) fn review_question() -> QuestionSpec {
    let choice = |id: &str, label: &str| Choice {
        id: id.into(),
        label: label.into(),
    };
    QuestionSpec {
        prompt: REVIEW_PROMPT.into(),
        options: vec![choice("1", REVIEW_APPROVE), choice("2", REVIEW_KEEP)],
        multiple: false,
        free_text: true,
    }
}

/// The mode in force: the last `session.status.mode` of the log, else
/// `Normal`.
pub fn mode_of(events: &[SessionEvent]) -> Mode {
    let modes = events.iter().rev().find_map(|e| match &e.event {
        Event::SessionStatus(s) => s.mode.clone(),
        _ => None,
    });
    modes.unwrap_or(Mode::Normal)
}

impl Session {
    /// The person changed the mode: a `session.status` with the mode, the
    /// status as it stands, and the notice for the model. The same mode
    /// again writes nothing.
    pub(crate) fn set_mode(&mut self, mode: Mode) {
        if mode_of(&self.events) == mode {
            return;
        }
        self.write_mode(mode.clone());
        let text = match mode {
            Mode::Plan => PLAN_MODE_ON,
            _ => PLAN_MODE_OFF,
        };
        self.queue_notice(Notice::plain(text));
    }

    /// A `session.status` that changes the mode, the status as it stands.
    pub(crate) fn write_mode(&mut self, mode: Mode) {
        let status = self.events.iter().rev().find_map(|e| match &e.event {
            Event::SessionStatus(s) => Some(s.status.clone()),
            _ => None,
        });
        self.emit_apart(Event::SessionStatus(SessionStatus {
            status: status.unwrap_or(Status::Active),
            reason: None,
            calls: Vec::new(),
            deadline: None,
            mode: Some(mode),
        }));
    }
}
