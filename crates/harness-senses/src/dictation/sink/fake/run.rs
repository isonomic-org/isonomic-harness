// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fake's insert: the refusals, then the ladder over its three
//! methods.

use super::{ClipboardWrite, Inner, Posted};
use crate::dictation::apps::is_code_app;
use crate::dictation::breaks;
use crate::dictation::sink::Stroke;
use crate::dictation::sink::{key_strokes, ladder, paste_wait, refusal_order};
use crate::dictation::sink::{Attempt, ClipboardEnd, Focus, InsertMethod, Inserted};
use crate::dictation::sink::{PasteState, PasteStep, RefusalFacts, Seed, SinkError, SinkResult};
use harness_core::senses::errors;
use harness_core::SessionId;

/// The chord goes this long after the transcript is published.
const CHORD_MS: u64 = 60;
/// Paced typing: before the first character, and between characters.
const PACE_FIRST_MS: u64 = 50;
const PACE_MS: u64 = 4;

/// What a method did, beside the attempt.
#[derive(Default)]
struct Ran {
    clipboard: Option<ClipboardEnd>,
    error: Option<SinkError>,
}

impl Inner {
    pub(super) fn insert(
        &mut self,
        session: &SessionId,
        text: &str,
        at: &Focus,
    ) -> SinkResult<Inserted> {
        let now = self.current();
        if now.app.id != at.app.id || now.id != at.id {
            return Err(SinkError::new(errors::TYPING_MOVED, "The focus moved."));
        }
        let facts = RefusalFacts {
            secure: now.secure,
            protected: now.protected,
            takes_text: now.field.is_some(),
            ..self.facts
        };
        if let Some(code) = refusal_order(&facts) {
            return Err(SinkError::new(code, "This field takes no dictated text."));
        }
        if (self.code_app || is_code_app(&now.app.id)) && text.chars().any(breaks) {
            let why = "A code app takes no line break.";
            return Err(SinkError::new(errors::TYPING_LINE_BREAK, why));
        }
        let seed = if self.paced {
            Seed::Keys
        } else {
            Seed::Element
        };
        let mut order = self.memory.order(&now.app.id, seed);
        if let Some(first) = self.force.clone() {
            order.retain(|m| *m != first);
            order.insert(0, first);
        }
        let mut ran = Ran::default();
        let end = ladder(&order, &mut |m| self.attempt(m, text, &mut ran));
        if let Some(e) = ran.error {
            return Err(e);
        }
        let chars = text.chars().count();
        let (method, confirmed) = match end.last {
            Some((m, Attempt::Done)) => (m, true),
            Some((m, Attempt::Unconfirmed)) => (m, false),
            _ => {
                let why = "No way of typing worked here.";
                return Err(SinkError::new(errors::TYPING_FAILED, why));
            }
        };
        if confirmed {
            self.memory.confirmed(&now.app.id, method.clone(), self.now);
        }
        self.inserts.push((session.clone(), chars, method.clone()));
        let mut done = Inserted::new(now.app, method, chars, confirmed);
        done.clipboard = ran.clipboard;
        Ok(done)
    }

    fn attempt(&mut self, method: InsertMethod, text: &str, ran: &mut Ran) -> Attempt {
        let scripted = self
            .outcomes
            .iter()
            .find(|(m, _)| *m == method)
            .map(|(_, a)| *a);
        if scripted == Some(Attempt::Refused) {
            return Attempt::Refused;
        }
        let worked = match method {
            InsertMethod::Element if self.facts.element_settable => {
                self.field.insert(text);
                Attempt::Done
            }
            InsertMethod::Paste if self.facts.may_post => self.paste(text, ran),
            InsertMethod::Keys if self.facts.may_post => self.keys(text, ran),
            _ => Attempt::Refused,
        };
        match (worked, scripted) {
            (Attempt::Done, Some(Attempt::Unconfirmed)) => Attempt::Unconfirmed,
            (w, _) => w,
        }
    }

    fn paste(&mut self, text: &str, ran: &mut Ran) -> Attempt {
        let snapshot = self.clipboard.clone();
        let t0 = self.now;
        self.clipboard = Some(text.to_owned());
        self.writes.push(ClipboardWrite::Publish);
        let chord = t0 + CHORD_MS;
        let mut state = PasteState {
            published_at: t0,
            injected_at: None,
            receipts: Vec::new(),
            taken: false,
            lazy: self.lazy,
        };
        let mut pasted = false;
        let mut t = t0;
        let (read, restore) = loop {
            if t == chord {
                state.injected_at = Some(chord);
                self.keys.push(Posted::Paste);
                if !self.lazy {
                    self.field.insert(text);
                    pasted = true;
                }
            }
            if self.lazy && !state.taken && self.reads.iter().any(|r| chord + r == t) {
                state.receipts.push(t);
                if !pasted {
                    self.field.insert(text);
                    pasted = true;
                }
            }
            if let Some((ms, new)) = &self.external {
                if t0 + ms == t {
                    self.clipboard = Some(new.clone());
                    state.taken = true;
                }
            }
            if let PasteStep::Finish { read, restore } = paste_wait(&state, t) {
                break (read, restore);
            }
            t += 1;
        };
        self.now = t;
        ran.clipboard = Some(if state.taken {
            ClipboardEnd::Changed
        } else if restore {
            self.writes.push(match snapshot {
                Some(_) => ClipboardWrite::Restore,
                None => ClipboardWrite::Clear,
            });
            self.clipboard = snapshot;
            ClipboardEnd::Restored
        } else {
            ClipboardEnd::Kept
        });
        if read {
            Attempt::Done
        } else {
            Attempt::Unconfirmed
        }
    }

    fn keys(&mut self, text: &str, ran: &mut Ran) -> Attempt {
        if !self.paced {
            for stroke in key_strokes(text) {
                self.type_stroke(&stroke);
                self.keys.push(Posted::Stroke(stroke));
            }
            return Attempt::Done;
        }
        self.now += PACE_FIRST_MS;
        let start = self.current();
        for (typed, stroke) in one_by_one(text).into_iter().enumerate() {
            let moved = match &mut self.move_after {
                Some((0, f)) => Some(f.clone()),
                _ => None,
            };
            if let Some(f) = moved {
                self.focus = f;
                self.move_after = None;
            }
            let now = self.current();
            if now.id != start.id || now.app.id != start.app.id {
                let mut e = SinkError::new(errors::TYPING_MOVED, "The focus moved.");
                e.chars = typed;
                e.method = Some(InsertMethod::Keys);
                ran.error = Some(e);
                return Attempt::Unconfirmed;
            }
            self.type_stroke(&stroke);
            self.keys.push(Posted::Stroke(stroke));
            if let Some((n, _)) = &mut self.move_after {
                *n = n.saturating_sub(1);
            }
            self.now += PACE_MS;
        }
        Attempt::Done
    }

    fn type_stroke(&mut self, stroke: &Stroke) {
        match stroke {
            Stroke::Text(units) => self.field.insert(&String::from_utf16_lossy(units)),
            Stroke::LineBreak => self.field.insert("\n"),
        }
    }
}

/// Paced typing: one character, or one line break, per key event.
fn one_by_one(text: &str) -> Vec<Stroke> {
    let mut out = Vec::new();
    for stroke in key_strokes(text) {
        match stroke {
            Stroke::Text(units) => {
                let mut buf = [0; 2];
                for c in String::from_utf16_lossy(&units).chars() {
                    out.push(Stroke::Text(c.encode_utf16(&mut buf).to_vec()));
                }
            }
            Stroke::LineBreak => out.push(Stroke::LineBreak),
        }
    }
    out
}
