// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A reply the log saved while it streamed (`assistant.partial`), paced
//! so a re-run saves it as the log has it.
//!
//! The loop saves on the first streamed event at least
//! `PARTIAL_SAVE_MS` after its last save, and saves what the live channel
//! showed. So the event that first brings what is shown up to a save
//! comes at that save's time, the events before it at the time of the
//! save before (too soon for one), and the reply's last event at the time
//! its `assistant` or `attempt` was written. Every time is one the log
//! holds, so the driver's clock stops there.

use super::drive::HANG;
use crate::memory::scripted::{Events, Timed};
use harness_core::*;
use harness_log::ModelEvent;
use harness_tools::LiveReply;

/// The code of a derived event that holds the events after it until the
/// clock reads its `retry_after_ms`, a clock time. The driver takes it out.
const UNTIL: &str = "rerun.until";

/// What the log holds of one request's saves.
#[derive(Default)]
pub(super) struct Saved {
    /// Each save: its time and what it added.
    pub(super) saves: Vec<(Millis, Vec<Block>)>,
    /// When the request's `assistant` or `attempt` was written.
    pub(super) end: Millis,
    /// The events were derived one per block, from an attempt, which
    /// records no stream: they may be cut where a save ends.
    pub(super) split: bool,
}

/// A hold until the clock reads `at`.
fn until(at: Millis) -> Result<ModelEvent, ErrorInfo> {
    Err(ErrorInfo {
        retry_after_ms: Some(at),
        ..ErrorInfo::new(UNTIL, "held until the clock reads its time")
    })
}

/// The clock time `e` holds the events after it until, if it is a hold.
fn held_until(e: &Result<ModelEvent, ErrorInfo>) -> Option<Millis> {
    match e {
        Err(err) if err.code == UNTIL => err.retry_after_ms,
        _ => None,
    }
}

/// `events` with the holds that make the loop save what `saved` says,
/// when it says. Unchanged when the saves do not match the events.
pub(super) fn pace(events: Events, saved: &Saved) -> Events {
    let mut want = Vec::new();
    let mut targets = Vec::new();
    for (at, content) in &saved.saves {
        extend_reply(&mut want, content);
        targets.push((*at, want.clone()));
    }
    let mut targets = targets.into_iter().peekable();
    let (mut out, mut sim) = (Vec::new(), Sim::default());
    let last = events.len().saturating_sub(1);
    for (n, e) in events.iter().enumerate() {
        let (text, reasoning) = match e {
            Ok(ModelEvent::Text(t)) => (t, false),
            Ok(ModelEvent::Reasoning(t)) => (t, true),
            Err(err) if err.code == HANG => {
                out.push(e.clone());
                continue;
            }
            _ => {
                if n == last {
                    out.push(until(saved.end));
                }
                out.push(e.clone());
                continue;
            }
        };
        let ends: Vec<usize> = match saved.split {
            true => (1..=text.len())
                .filter(|i| text.is_char_boundary(*i))
                .collect(),
            false => vec![text.len()],
        };
        let (mut fed, mut from) = (0, 0);
        for end in ends {
            sim.push(&text[fed..end], reasoning);
            fed = end;
            let Some((at, _)) = targets.next_if(|(_, w)| sim.live.shown() == w.as_slice()) else {
                continue;
            };
            out.push(until(at));
            out.push(piece(&text[from..end], reasoning));
            from = end;
        }
        if from < text.len() {
            out.push(piece(&text[from..], reasoning));
        }
    }
    match targets.peek() {
        None => out,
        Some(_) => events,
    }
}

fn piece(text: &str, reasoning: bool) -> Result<ModelEvent, ErrorInfo> {
    Ok(match reasoning {
        true => ModelEvent::Reasoning(text.to_owned()),
        false => ModelEvent::Text(text.to_owned()),
    })
}

/// A reply streamed as the loop streams it: its blocks, and what of them
/// the live channel shows.
#[derive(Default)]
struct Sim {
    blocks: Vec<Block>,
    live: LiveReply,
}

impl Sim {
    fn push(&mut self, text: &str, reasoning: bool) {
        let block = match reasoning {
            true => Block::Reasoning {
                text: text.to_owned(),
                elapsed_ms: None,
            },
            false => Block::text(text),
        };
        extend_reply(&mut self.blocks, &[block]);
        let i = self.blocks.len() - 1;
        match &self.blocks[i] {
            Block::Text { text } => {
                self.live.text(i, text);
            }
            _ => self.live.reasoning(text),
        }
    }
}

/// Each event at the time of the hold before it, the holds taken out;
/// the events as they are when there is none.
pub(super) fn timed(events: Events) -> Result<Timed, Events> {
    if !events.iter().any(|e| held_until(e).is_some()) {
        return Err(events);
    }
    let mut at = 0;
    let timed = events.into_iter().filter_map(|e| match held_until(&e) {
        Some(t) => {
            at = t;
            None
        }
        None => Some((at, e)),
    });
    Ok(timed.collect())
}
