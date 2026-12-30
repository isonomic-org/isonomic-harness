// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Feedback (KIT-26): the person's judgment of a reply, or a remark on the
//! session, kept as a `feedback` event that no request, summary or search
//! ever reads. The owner only; nothing leaves the device.

use crate::exec::lock;
use crate::host::{Host, Slot};
use crate::types::*;
use harness_core::feedback::{current_feedback, feedback_errors as code};
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::Input as LoopInput;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The longest note, in bytes.
const NOTE_MAX: usize = 4096;
/// The longest category, in characters.
const CATEGORY_MAX: usize = 40;

fn refused(code: &str, text: &str) -> HostError {
    HostError::InvalidInput(format!("{code}: {text}"))
}

/// The event, checked: a rating or a note, a note and a category within
/// their limits, and an assistant message of the session when one is
/// named.
fn checked(slot: &Slot, f: Feedback) -> Result<Feedback, HostError> {
    let note = f
        .note
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty());
    if f.rating.is_none() && note.is_none() {
        return Err(refused(code::NOTE_BLANK, "give a rating or a note"));
    }
    if let Some(n) = note.as_ref().filter(|n| n.len() > NOTE_MAX) {
        let text = format!("the note is {} bytes; the limit is {NOTE_MAX}", n.len());
        return Err(refused(code::NOTE_TOO_LARGE, &text));
    }
    let label = |c: &String| {
        (1..=CATEGORY_MAX).contains(&c.chars().count())
            && c.chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
    };
    if f.category.as_ref().is_some_and(|c| !label(c)) {
        let text = format!("at most {CATEGORY_MAX} of a-z, 0-9 and _");
        return Err(refused("category", &text));
    }
    if let Some(seq) = f.message {
        let lp = lock(&slot.lp);
        let replied = lp.events().iter().any(|e| {
            e.session == slot.id && e.seq == seq && matches!(e.event, Event::Assistant(_))
        });
        if !replied {
            let text = format!("{seq} is not a reply of this session");
            return Err(refused(code::NOT_ASSISTANT_MESSAGE, &text));
        }
    }
    Ok(Feedback { note, ..f })
}

impl Host {
    /// Append one `feedback` event; the owner only. Returns its `seq`, or
    /// 0 while a step of the session runs: the event is then written when
    /// the step ends. Refusals are `InvalidInput` whose text starts with
    /// the code (`feedback.note_blank`, `feedback.note_too_large`,
    /// `feedback.not_assistant_message`, or `category` for a bad label).
    pub fn record_feedback(
        &self,
        caller: &Caller,
        session: &SessionId,
        message: Option<Seq>,
        rating: Option<Rating>,
        note: Option<String>,
        category: Option<String>,
    ) -> Fut<'_, Seq> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        Box::pin(async move {
            let slot = me.owned(&caller, &session).await?;
            let asked = Feedback {
                message,
                rating,
                note,
                category,
            };
            let f = checked(&slot, asked)?;
            let outs = me.apply(&slot, LoopInput::Notice(Event::Feedback(f))).await;
            // Only this submission's output can identify its sequence.
            // An identical event may already exist when this one queues.
            Ok(outs
                .iter()
                .find_map(|out| match out {
                    harness_loop::Output::Event(e) if matches!(e.event, Event::Feedback(_)) => {
                        Some(e.seq)
                    }
                    _ => None,
                })
                .unwrap_or(0))
        })
    }

    /// The feedback that holds now; the owner only.
    pub fn list_feedback(&self, caller: &Caller, session: &SessionId) -> Fut<'_, FeedbackNow> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        Box::pin(async move {
            let slot = me.owned(&caller, &session).await?;
            let lp = lock(&slot.lp);
            let own: Vec<SessionEvent> = (lp.events().iter())
                .filter(|e| e.session == slot.id)
                .cloned()
                .collect();
            Ok(current_feedback(&own))
        })
    }
}
