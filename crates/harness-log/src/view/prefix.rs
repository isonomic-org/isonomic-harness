// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reuse hints of a request and its comparison with the previous
//! reply or summary request the view built.
//!
//! A request's leading parts are its system text (one part when not
//! empty), each tool and each message, in that order. Each part has a
//! hash of its canonical JSON, and a chain links them: `chain[i]` is the
//! hash of `chain[i - 1]` and part `i`. Two requests share the leading
//! parts whose chain values are equal.

use super::HistoryView;
use crate::model::{Message, ModelRequest, Part, RequestHints, Role};
use harness_core::future::fnv1a64;
use harness_core::*;

/// The longest cache key; a longer one is replaced by its hash.
pub const CACHE_KEY_MAX: usize = 80;

/// Why a request's leading part differs from the previous one's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PrefixReason {
    /// The system text changed.
    System,
    /// The tool list changed.
    Tools,
    /// A compacted event lies between the two steps.
    Compaction,
    /// The two steps name different models.
    Model,
    /// The memory shown changed: a newer memory block took the place of
    /// an older one, or one step withholds memory and the other does not.
    Memory,
    /// A turn left the history: one that ended rejected or refused, or
    /// one marked fresh, whose requests hold no earlier turn and which
    /// later requests leave out once it ended.
    Dropped,
    /// A summary request leaves out the open turn's messages, which the
    /// previous request held.
    OpenTurn,
    /// A continued reply extended the previous last assistant message.
    ContinueEdit,
    /// An older picture left the request: a model that reads images is
    /// sent the newest ones only.
    Pictures,
    /// None of the above. A defect.
    Unknown,
}

/// Comparison of a reply request with the session's previous one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixReport {
    /// The step the report is for.
    pub step: StepId,
    /// False when system, tools and all of the previous request's
    /// messages lead this request unchanged, or when the only change is
    /// the continue edit.
    pub prefix_changed: bool,
    /// Sorted, no duplicates. Empty when nothing changed; only
    /// `ContinueEdit` when that is the only change.
    pub reasons: Vec<PrefixReason>,
    /// Leading messages both requests hold.
    pub carried: u32,
}

/// Counts of the events that reach back into earlier messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Marks {
    pub compactions: u64,
    pub memory: u64,
    pub dropped: u64,
}

/// The last reply or summary request the view built.
#[derive(Clone, Debug)]
pub(super) struct Built {
    step: StepId,
    model: String,
    system: u64,
    tools: u64,
    /// One value per part.
    chain: Vec<u64>,
    /// One hash per message, not chained.
    messages: Vec<u64>,
    last: Option<Message>,
    prefill: bool,
    withheld: bool,
    /// The request of a summary step.
    summary: bool,
    /// The pictures its image parts show, oldest first.
    pictures: Vec<BlobId>,
    marks: Marks,
    hints: RequestHints,
    report: Option<PrefixReport>,
}

/// FNV-1a 64 that takes bytes as they are written.
struct Fnv(u64);

impl Fnv {
    fn new(seed: u64) -> Self {
        let mut h = Fnv(0xcbf2_9ce4_8422_2325);
        h.eat(&seed.to_le_bytes());
        h
    }

    fn eat(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

impl std::io::Write for Fnv {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.eat(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The hash of one part's canonical JSON, tagged by its kind.
fn hash_of(tag: u8, value: &impl serde::Serialize) -> u64 {
    let mut h = Fnv::new(u64::from(tag));
    serde_json::to_writer(&mut h, value).expect("a request part serializes");
    h.0
}

/// `key` and `suffix`, with a key too long replaced by its hash.
fn fit(key: &str, suffix: &str) -> String {
    if key.len() + suffix.len() <= CACHE_KEY_MAX {
        format!("{key}{suffix}")
    } else {
        format!("{}{suffix}", fnv1a64(key.as_bytes()))
    }
}

/// Whether `b` is `a` with text added to its last text part or parts
/// added at its end.
fn extends(a: &Message, b: &Message) -> bool {
    if a.role != Role::Assistant || b.role != a.role || b.content.len() < a.content.len() {
        return false;
    }
    let Some((last, head)) = a.content.split_last() else {
        return true;
    };
    let grown = match (last, &b.content[head.len()]) {
        (Part::Text { text: x }, Part::Text { text: y }) => y.starts_with(x.as_str()),
        (x, y) => x == y,
    };
    head == &b.content[..head.len()] && grown
}

impl HistoryView {
    /// The cache key for a step of this purpose: the session's key for a
    /// reply or summary step (a fork with no compaction of its own keeps
    /// its parent's), followed by `:summary` when a summary runs on
    /// another model than the replies; the session's own id followed by
    /// `:title` for a title step.
    pub fn cache_key(&self, purpose: &Purpose, model: &str) -> String {
        let own = self.own.as_ref().unwrap_or(&self.session);
        let key = self.key.as_ref().unwrap_or(&self.session);
        match purpose {
            Purpose::Title => fit(own.as_str(), ":title"),
            Purpose::Summary if self.model().is_some_and(|m| m != model) => {
                fit(key.as_str(), ":summary")
            }
            _ => fit(key.as_str(), ""),
        }
    }

    /// True once the session's own log holds a compacted event.
    pub fn compacted_here(&self) -> bool {
        self.compacted_here
    }

    /// The model of the last reply step, if any.
    pub fn model(&self) -> Option<&str> {
        self.reply_model.as_deref()
    }

    /// The report made by the last `request` for a reply or summary
    /// step; `None` when it was the first the view built.
    pub fn last_report(&self) -> Option<&PrefixReport> {
        self.built.as_ref().and_then(|b| b.report.as_ref())
    }

    /// Notes which session an event belongs to: the key moves to a
    /// session at its first compaction.
    pub(super) fn track_session(&mut self, e: &SessionEvent) {
        if self.own.as_ref() != Some(&e.session) {
            self.key.get_or_insert_with(|| e.session.clone());
            self.own = Some(e.session.clone());
            self.compacted_here = false;
        }
        if matches!(e.event, Event::Compacted(_)) {
            self.compacted_here = true;
            self.key = Some(e.session.clone());
        }
    }

    /// Fills the hints of `req`, the request of `step`, and for a reply
    /// or summary step compares it with the last one built.
    pub(super) fn hint(&mut self, step: &StepId, req: &mut ModelRequest) {
        let purpose = self.purposes.get(step).cloned().unwrap_or(Purpose::Reply);
        let cache_key = Some(self.cache_key(&purpose, &req.model));
        if purpose == Purpose::Title {
            req.hints = RequestHints {
                stable_prefix: None,
                cache_key,
            };
            return;
        }
        if let Some(b) = self.built.as_ref().filter(|b| &b.step == step) {
            req.hints = b.hints.clone();
            return;
        }
        let system = hash_of(0, &req.system);
        let tools = hash_of(1, &req.tools);
        let mut parts: Vec<u64> = Vec::new();
        if !req.system.is_empty() {
            parts.push(system);
        }
        parts.extend(req.tools.iter().map(|t| hash_of(1, t)));
        let messages: Vec<u64> = req.messages.iter().map(|m| hash_of(2, m)).collect();
        parts.extend(&messages);
        let mut chain = Vec::with_capacity(parts.len());
        for p in parts {
            let mut h = Fnv::new(chain.last().copied().unwrap_or(0));
            h.eat(&p.to_le_bytes());
            chain.push(h.0);
        }
        let withheld = matches!(
            self.step_start(step).and_then(|s| s.memory_policy.as_ref()),
            Some(MemoryPolicy::Withheld | MemoryPolicy::Off)
        );
        let mut built = Built {
            step: step.clone(),
            model: req.model.clone(),
            system,
            tools,
            chain,
            messages,
            last: req.messages.last().cloned(),
            prefill: req.prefill,
            withheld,
            summary: purpose == Purpose::Summary,
            pictures: crate::pictures::shown(&req.messages),
            marks: self.marks,
            hints: RequestHints::default(),
            report: None,
        };
        let prev = self.built.take();
        let stable = prev.as_ref().map(|p| {
            let n = p.chain.iter().zip(&built.chain);
            n.take_while(|(a, b)| a == b).count() as u32
        });
        built.report = prev.as_ref().map(|p| compare(p, &built, req));
        built.hints = RequestHints {
            stable_prefix: stable,
            cache_key,
        };
        req.hints = built.hints.clone();
        // The next request shares a summary request's conversation, not
        // the instruction at its end.
        if purpose == Purpose::Summary && crate::history::is_summary_ask(&req.messages) {
            built.chain.pop();
            built.messages.pop();
            let n = req.messages.len();
            built.last = n.checked_sub(2).map(|i| req.messages[i].clone());
        }
        self.built = Some(built);
    }

    fn step_start(&self, step: &StepId) -> Option<&StepStart> {
        let newest = self.start.as_ref().filter(|m| &m.step == step);
        let found =
            match newest {
                Some(m) => self.log.get(m.index),
                None => self.log.iter().rev().find(|e| {
                    e.step.as_ref() == Some(step) && matches!(e.event, Event::StepStart(_))
                }),
            };
        match &found?.event {
            Event::StepStart(s) => Some(s),
            _ => None,
        }
    }
}

/// The report for `b`, the request `req`, against `a`.
fn compare(a: &Built, b: &Built, req: &ModelRequest) -> PrefixReport {
    let lead = a.chain.iter().zip(&b.chain).take_while(|(x, y)| x == y);
    let lead = lead.count();
    let carried = a
        .messages
        .iter()
        .zip(&b.messages)
        .take_while(|(x, y)| x == y);
    let carried = carried.count();
    let whole = lead == a.chain.len();
    // All but the previous last message lead, and that one grew.
    let n = a.messages.len();
    let edit = !whole
        && a.prefill
        && n > 0
        && lead + 1 == a.chain.len()
        && match (&a.last, req.messages.get(n - 1)) {
            (Some(x), Some(y)) => extends(x, y),
            _ => false,
        };
    let mut reasons = Vec::new();
    let changed = !whole && !edit;
    if edit {
        reasons.push(PrefixReason::ContinueEdit);
    }
    if changed {
        let pairs = [
            (a.system != b.system, PrefixReason::System),
            (a.tools != b.tools, PrefixReason::Tools),
            (
                a.marks.compactions != b.marks.compactions,
                PrefixReason::Compaction,
            ),
            (a.model != b.model, PrefixReason::Model),
            (
                a.marks.memory != b.marks.memory || a.withheld != b.withheld,
                PrefixReason::Memory,
            ),
            (a.marks.dropped != b.marks.dropped, PrefixReason::Dropped),
            (
                a.pictures.iter().any(|p| !b.pictures.contains(p)),
                PrefixReason::Pictures,
            ),
            (
                b.summary && carried < a.messages.len(),
                PrefixReason::OpenTurn,
            ),
        ];
        reasons.extend(pairs.iter().filter(|(on, _)| *on).map(|(_, r)| *r));
        if reasons.is_empty() {
            reasons.push(PrefixReason::Unknown);
        }
    }
    PrefixReport {
        step: b.step.clone(),
        prefix_changed: changed,
        reasons,
        carried: carried as u32,
    }
}
