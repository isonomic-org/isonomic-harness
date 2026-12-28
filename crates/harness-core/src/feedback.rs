// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `feedback` (revision 11): a person's judgment of one reply, or a remark
//! on the whole session. Never part of a model request, a summary or a
//! search index; nothing leaves the device.

use crate::event::{Event, SessionEvent};
use crate::ids::Seq;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

open_enum!(
    /// A person's judgment of one reply.
    Rating {
        /// The reply was good.
        Positive,
        /// The reply was not.
        Negative,
    }
);

/// `feedback`: never part of a model request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feedback {
    /// The assistant message judged; absent for a remark on the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Seq>,
    /// The judgment; absent clears an earlier rating of the same message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<Rating>,
    /// The person's words, at most 4,096 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A label the window chose: at most 40 of `a-z`, `0-9` and `_`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// The values that hold now: the latest per message, and the latest
/// session remark.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedbackNow {
    /// Per assistant message, by its `seq`.
    pub messages: BTreeMap<Seq, Feedback>,
    /// The remark on the session.
    pub session: Option<Feedback>,
}

/// What a session's feedback events say now: per message the latest event
/// wins, and a later event without a rating clears the rating; events
/// without a message set the session remark, the latest winning.
pub fn current_feedback(events: &[SessionEvent]) -> FeedbackNow {
    let mut now = FeedbackNow::default();
    for e in events {
        let Event::Feedback(f) = &e.event else {
            continue;
        };
        match f.message {
            Some(seq) => {
                now.messages.insert(seq, f.clone());
            }
            None => now.session = Some(f.clone()),
        }
    }
    now
}

/// The codes of a refused `record_feedback`.
pub mod feedback_errors {
    /// The note is over 4,096 bytes.
    pub const NOTE_TOO_LARGE: &str = "feedback.note_too_large";
    /// Neither a rating nor a note that is not blank.
    pub const NOTE_BLANK: &str = "feedback.note_blank";
    /// The message named is not an assistant message of the session.
    pub const NOT_ASSISTANT_MESSAGE: &str = "feedback.not_assistant_message";
    /// Every code above.
    pub const ALL: &[&str] = &[NOTE_TOO_LARGE, NOTE_BLANK, NOT_ASSISTANT_MESSAGE];
}
