// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The two passes of model history, shared by [`crate::history::history`]
//! and the view: [`Globals`], what later events of a log decide about
//! earlier ones (dropped and summarised turns, trims, the newest memory
//! block), and [`Live`], the messages built one event at a time under them.
//!
//! The view keeps a `Live` in step with the log and builds a new one only
//! when `Globals` change in a way that reaches back (a `compacted` event, a
//! turn that ended rejected or refused, a newer memory block). Built under
//! the same `Globals`, both give the same messages, so a request from the
//! view equals the one `request_for` rebuilds.

use crate::history::{trim_text, NOT_SHOWN};
use crate::model::*;
use crate::tokens::{message_twelfths, part_twelfths, Rate, MESSAGE_TWELFTHS};
use harness_core::*;
use std::collections::{BTreeMap, BTreeSet};

/// What later events decide about earlier ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Globals {
    /// Turns that ended rejected or refused, and a skipped turn.
    pub dropped: BTreeSet<TurnId>,
    /// Turns a summary or the fixed note stands for.
    pub summarized: BTreeSet<TurnId>,
    /// The newest summary a model wrote.
    pub summary: Option<String>,
    /// Turns were left out behind the fixed note since that summary.
    pub note: bool,
    /// Trimmed results, by call: head and tail bytes.
    pub trims: BTreeMap<CallId, (u64, u64)>,
    /// The `system(context)` whose memory goes to the model.
    pub newest_memory: Option<Seq>,
}

impl Globals {
    /// The first pass over `events`; `skip` leaves out one turn.
    pub fn of(
        events: &[SessionEvent],
        skip: Option<&TurnId>,
        purposes: &BTreeMap<StepId, Purpose>,
    ) -> Self {
        let mut g = Globals::default();
        for e in events {
            g.take(e);
        }
        if let Some(t) = skip {
            g.dropped.insert(t.clone());
        }
        g.newest_memory = g.newest(events, purposes);
        g
    }

    /// Takes one event of the first pass (not the memory block).
    pub fn take(&mut self, e: &SessionEvent) {
        match &e.event {
            Event::TurnEnd(t) if ends_dropped(t) => {
                self.dropped.extend(e.turn.clone());
            }
            Event::Compacted(c) => self.compacted(c),
            _ => {}
        }
    }

    /// Takes a `compacted` event.
    pub fn compacted(&mut self, c: &Compacted) {
        for t in &c.trimmed {
            self.trims
                .insert(t.call.clone(), (t.head_bytes, t.tail_bytes));
        }
        if let Some(s) = &c.summary {
            self.summarized.extend(s.turns.iter().cloned());
            self.note = s.text == NOT_SHOWN;
            if !self.note {
                self.summary = Some(s.text.clone());
            }
        }
    }

    /// Whether events of `turn` reach the messages.
    pub fn kept(&self, turn: Option<&TurnId>) -> bool {
        turn.is_none_or(|t| !self.dropped.contains(t) && !self.summarized.contains(t))
    }

    /// Whether `e` is a memory block the model may be given: a kept
    /// `system(context)` with memory, outside side steps.
    pub fn memory_block(&self, e: &SessionEvent, purposes: &BTreeMap<StepId, Purpose>) -> bool {
        self.kept(e.turn.as_ref())
            && in_reply(e, purposes)
            && matches!(&e.event,
                Event::System(s) if s.origin == SystemOrigin::Context && !s.memory.is_empty())
    }

    fn newest(&self, events: &[SessionEvent], purposes: &BTreeMap<StepId, Purpose>) -> Option<Seq> {
        let mut blocks = events.iter().filter(|e| self.memory_block(e, purposes));
        blocks.next_back().map(|e| e.seq)
    }
}

/// A turn end that takes the turn out of history.
pub(crate) fn ends_dropped(t: &TurnEnd) -> bool {
    matches!(t.stop, TurnStop::Rejected | TurnStop::Refused)
}

/// The purpose of every step of `events`.
pub(crate) fn purposes(events: &[SessionEvent]) -> BTreeMap<StepId, Purpose> {
    events
        .iter()
        .filter_map(|e| match (&e.event, &e.step) {
            (Event::StepStart(s), Some(id)) => Some((id.clone(), s.purpose.clone())),
            _ => None,
        })
        .collect()
}

/// An event outside any step, or in a reply step.
pub(crate) fn in_reply(e: &SessionEvent, purposes: &BTreeMap<StepId, Purpose>) -> bool {
    e.step
        .as_ref()
        .is_none_or(|s| purposes.get(s) == Some(&Purpose::Reply))
}

/// The text blocks of `blocks`, joined by a newline.
pub(crate) fn texts(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Twelfths of a message as sent, and with its memory withheld.
pub(crate) type Cost = (u64, u64);

/// A tool result the messages show.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub call: CallId,
    pub seq: Seq,
    /// Bytes of the result's text as recorded.
    pub text_len: u64,
    /// The step of its call (the result's own step without one).
    pub step: Option<StepId>,
    /// The turn whose message holds it.
    pub owner: Option<TurnId>,
}

/// Results of one step waiting for its end.
#[derive(Clone, Debug)]
struct Group {
    step: StepId,
    parts: Vec<(usize, Part)>,
    owner: Option<TurnId>,
    cost: Cost,
}

/// The messages, built event by event.
#[derive(Clone, Debug, Default)]
pub(crate) struct Live {
    /// Keep twelfths with this rate; `None` keeps none.
    rate: Option<Rate>,
    pub msgs: Vec<Message>,
    /// The turn whose event made each message.
    pub owner: Vec<Option<TurnId>>,
    pub cost: Vec<Cost>,
    turn_user: BTreeMap<TurnId, usize>,
    step_msg: BTreeMap<StepId, usize>,
    call_order: BTreeMap<CallId, usize>,
    call_step: BTreeMap<CallId, StepId>,
    ended: BTreeSet<StepId>,
    groups: Vec<Group>,
    summary_placed: bool,
    /// The message the summary and the note stand in.
    pub summary_msg: Option<usize>,
    /// Shown results, in log order.
    pub shown: Vec<Shown>,
    shown_calls: BTreeSet<CallId>,
    /// Where a flushed result's message is.
    result_msg: BTreeMap<CallId, usize>,
    /// Every message, waiting results included.
    pub total: Cost,
    /// The messages of each turn.
    pub turns: BTreeMap<TurnId, Cost>,
    /// A message holds more than one turn's events, or a result stands
    /// apart from its step: sums by turn are not exact.
    pub tangled: bool,
    /// Twelfths of results measured before, by call, seq and trim.
    pub cache: BTreeMap<(CallId, Seq, bool), Cost>,
}

fn loose() -> StepId {
    StepId::from("")
}

impl Live {
    /// Empty; `rate` keeps the twelfths of every message.
    pub fn new(rate: Option<Rate>) -> Self {
        Live {
            rate,
            ..Live::default()
        }
    }

    /// Takes one event under `g`.
    pub fn push(&mut self, e: &SessionEvent, g: &Globals, purposes: &BTreeMap<StepId, Purpose>) {
        if let Some(t) = &e.turn {
            if g.dropped.contains(t) {
                return;
            }
            if g.summarized.contains(t) {
                if !self.summary_placed {
                    let texts = g.summary.iter().cloned();
                    let texts = texts.chain(g.note.then(|| NOT_SHOWN.to_owned()));
                    let content: Vec<Part> = texts.map(|text| Part::Summary { text }).collect();
                    if !content.is_empty() {
                        self.summary_msg = Some(self.add(Role::User, content, None));
                    }
                    self.summary_placed = true;
                }
                return;
            }
        }
        if !in_reply(e, purposes) {
            return;
        }
        let pushes = match &e.event {
            Event::System(s) => s.origin == SystemOrigin::Context,
            ev => matches!(
                ev,
                Event::User(_) | Event::Assistant(_) | Event::ToolCall(_)
            ),
        };
        if pushes {
            self.flush(Some(&loose()));
        }
        match &e.event {
            Event::User(u) => {
                let i = self.add(Role::User, parts(&u.content), e.turn.clone());
                if let Some(t) = &e.turn {
                    self.turn_user.insert(t.clone(), i);
                }
            }
            Event::System(s) if s.origin == SystemOrigin::Context => self.context(e, s, g),
            Event::Assistant(a) => {
                let new = parts(&a.content);
                let last = self.msgs.iter().rposition(|m| m.role == Role::Assistant);
                let target = match (a.continues, last) {
                    (Some(_), Some(i)) => {
                        for p in new {
                            match (self.msgs[i].content.last_mut(), p) {
                                (Some(Part::Text { text }), Part::Text { text: more }) => {
                                    text.push_str(&more)
                                }
                                (_, p) => self.msgs[i].content.push(p),
                            }
                        }
                        self.tangled = true;
                        self.measure(i);
                        i
                    }
                    _ => self.add(Role::Assistant, new, e.turn.clone()),
                };
                if let Some(s) = &e.step {
                    self.step_msg.insert(s.clone(), target);
                }
            }
            Event::ToolCall(c) => {
                let i = match e.step.as_ref().and_then(|s| self.step_msg.get(s)) {
                    Some(&i) => i,
                    None => self.add(Role::Assistant, vec![], e.turn.clone()),
                };
                self.msgs[i].content.push(Part::ToolCall {
                    call: c.call.clone(),
                    tool: c.tool.clone(),
                    input: c.input.clone(),
                });
                self.measure(i);
                let n = self.call_order.len();
                self.call_order.insert(c.call.clone(), n);
                if let Some(s) = &e.step {
                    self.call_step.insert(c.call.clone(), s.clone());
                }
            }
            Event::ToolResult(r) => self.result(e, r, g),
            Event::StepEnd(_) => {
                self.flush(e.step.as_ref());
                self.ended.extend(e.step.clone());
            }
            _ => {}
        }
    }

    fn context(&mut self, e: &SessionEvent, s: &System, g: &Globals) {
        // The context text, then the memory placed for the turn when it
        // is the newest block.
        let text = (!s.text.is_empty()).then(|| Part::Context {
            text: s.text.clone(),
        });
        let newest = g.newest_memory == Some(e.seq);
        let memory = s.memory.iter().filter(|_| newest).map(|m| Part::MemoryRef {
            id: m.id.clone(),
            revision: m.revision,
            hash: m.hash.clone(),
        });
        let lead: Vec<Part> = text.into_iter().chain(memory).collect();
        if lead.is_empty() {
            return;
        }
        match e.turn.as_ref().and_then(|t| self.turn_user.get(t)) {
            Some(&i) => {
                self.msgs[i].content.splice(0..0, lead);
                self.measure(i);
            }
            None => {
                let i = self.add(Role::User, lead, e.turn.clone());
                if let Some(t) = &e.turn {
                    self.turn_user.insert(t.clone(), i);
                }
            }
        }
    }

    fn result(&mut self, e: &SessionEvent, r: &ToolResult, g: &Globals) {
        let mut content = parts(&r.content);
        if let Some(&(head, tail)) = g.trims.get(&r.call) {
            content = vec![Part::Text {
                text: trim_text(&texts(&r.content), head, tail),
            }];
        }
        let part = Part::ToolResult {
            call: r.call.clone(),
            outcome: r.outcome.clone(),
            content,
        };
        let n = self.call_order.get(&r.call).copied().unwrap_or(usize::MAX);
        // Without a step id, with its call's step while that is open;
        // otherwise where it stands.
        let step = e.step.clone().unwrap_or_else(|| {
            let open = self
                .call_step
                .get(&r.call)
                .filter(|s| !self.ended.contains(*s));
            open.cloned().unwrap_or_else(loose)
        });
        if self.rate.is_some() {
            let key = (r.call.clone(), e.seq, g.trims.contains_key(&r.call));
            let cost = match self.cache.get(&key) {
                Some(&c) => c,
                None => self.part_cost(&part),
            };
            self.cache.insert(key, cost);
            self.tangled |= step == loose() || !self.shown_calls.insert(r.call.clone());
            self.shown.push(Shown {
                call: r.call.clone(),
                seq: e.seq,
                text_len: texts(&r.content).len() as u64,
                step: self.call_step.get(&r.call).cloned().or(e.step.clone()),
                owner: e.turn.clone(),
            });
            let at = self.groups.iter().position(|x| x.step == step);
            let owner = match at {
                Some(i) => self.groups[i].owner.clone(),
                None => e.turn.clone(),
            };
            self.tangled |= owner != e.turn;
            let added = match at {
                Some(_) => cost,
                None => (cost.0 + MESSAGE_TWELFTHS, cost.1 + MESSAGE_TWELFTHS),
            };
            self.charge(owner.as_ref(), added, true);
            match at {
                Some(i) => {
                    let g = &mut self.groups[i];
                    g.cost = (g.cost.0 + added.0, g.cost.1 + added.1);
                }
                None => self.groups.push(Group {
                    step: step.clone(),
                    parts: Vec::new(),
                    owner,
                    cost: added,
                }),
            }
        }
        match self.groups.iter_mut().find(|x| x.step == step) {
            Some(x) => x.parts.push((n, part)),
            None => self.groups.push(Group {
                step,
                parts: vec![(n, part)],
                owner: e.turn.clone(),
                cost: (0, 0),
            }),
        }
    }

    /// Results waiting for `step` (or all of them) become messages.
    fn flush(&mut self, step: Option<&StepId>) {
        let mut keep = Vec::new();
        for mut g in std::mem::take(&mut self.groups) {
            if step.is_none_or(|x| x == &g.step) {
                g.parts.sort_by_key(|(n, _)| *n);
                let i = self.msgs.len();
                for (_, p) in &g.parts {
                    if let Part::ToolResult { call, .. } = p {
                        self.result_msg.insert(call.clone(), i);
                    }
                }
                self.msgs.push(Message {
                    role: Role::Tool,
                    content: g.parts.into_iter().map(|(_, p)| p).collect(),
                });
                self.owner.push(g.owner);
                self.cost.push(g.cost);
            } else {
                keep.push(g);
            }
        }
        self.groups = keep;
    }

    /// The messages as a request holds them: waiting results last.
    pub fn messages(&self) -> Vec<Message> {
        let mut out = self.msgs.clone();
        for g in &self.groups {
            let mut parts = g.parts.clone();
            parts.sort_by_key(|(n, _)| *n);
            out.push(Message {
                role: Role::Tool,
                content: parts.into_iter().map(|(_, p)| p).collect(),
            });
        }
        out
    }

    /// Twelfths of the results waiting for their step's end.
    pub fn pending_cost(&self) -> Cost {
        let costs = self.groups.iter().map(|g| g.cost);
        costs.fold((0, 0), |a, c| (a.0 + c.0, a.1 + c.1))
    }

    /// The messages, taking them.
    pub fn into_messages(mut self) -> Vec<Message> {
        self.flush(None);
        self.msgs
    }

    /// The shown result part of `call`.
    #[allow(dead_code)]
    pub fn result_part(&self, call: &CallId) -> Option<&Part> {
        let is = |p: &&Part| matches!(p, Part::ToolResult { call: c, .. } if c == call);
        match self.result_msg.get(call) {
            Some(&i) => self.msgs[i].content.iter().find(is),
            None => self
                .groups
                .iter()
                .flat_map(|g| g.parts.iter().map(|(_, p)| p))
                .find(is),
        }
    }

    /// Index of the message holding the reply of `step`.
    pub fn step_message(&self, step: &StepId) -> Option<usize> {
        self.step_msg.get(step).copied()
    }

    fn add(&mut self, role: Role, content: Vec<Part>, owner: Option<TurnId>) -> usize {
        self.msgs.push(Message { role, content });
        self.owner.push(owner);
        self.cost.push((0, 0));
        let i = self.msgs.len() - 1;
        self.measure(i);
        i
    }

    /// Measures message `i` again after a change.
    fn measure(&mut self, i: usize) {
        let Some(rate) = self.rate else { return };
        let new = message_cost(&self.msgs[i], rate);
        let old = std::mem::replace(&mut self.cost[i], new);
        let owner = self.owner[i].clone();
        self.charge(owner.as_ref(), old, false);
        self.charge(owner.as_ref(), new, true);
    }

    fn charge(&mut self, owner: Option<&TurnId>, cost: Cost, add: bool) {
        let apply = |to: &mut Cost| {
            if add {
                *to = (to.0 + cost.0, to.1 + cost.1);
            } else {
                *to = (to.0 - cost.0, to.1 - cost.1);
            }
        };
        apply(&mut self.total);
        if let Some(t) = owner {
            apply(self.turns.entry(t.clone()).or_default());
        }
    }

    fn part_cost(&self, part: &Part) -> Cost {
        let rate = self.rate.unwrap_or_default();
        let plain = part_twelfths(part, rate);
        if !has_memory(std::slice::from_ref(part)) {
            return (plain, plain);
        }
        let mut held = vec![part.clone()];
        crate::recall::withhold(&mut held);
        (plain, held.iter().map(|p| part_twelfths(p, rate)).sum())
    }
}

/// Twelfths of `m` as sent and with its memory withheld.
pub(crate) fn message_cost(m: &Message, rate: Rate) -> Cost {
    let plain = message_twelfths(m, rate);
    if !has_memory(&m.content) {
        return (plain, plain);
    }
    let mut held = m.clone();
    crate::recall::withhold(&mut held.content);
    (plain, message_twelfths(&held, rate))
}

/// Whether `parts` hold a memory reference, in a result too.
pub(crate) fn has_memory(parts: &[Part]) -> bool {
    parts.iter().any(|p| match p {
        Part::MemoryRef { .. } => true,
        Part::ToolResult { content, .. } => has_memory(content),
        _ => false,
    })
}

/// Model parts of log blocks.
pub(crate) fn parts(blocks: &[Block]) -> Vec<Part> {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(Part::Text { text: text.clone() }),
            Block::Attachment(a) => Some(Part::Attachment {
                name: a.name.clone(),
                media_type: a.media_type.clone(),
                text: a.text.clone().unwrap_or_default(),
            }),
            Block::Mention { target, id, label } => Some(Part::Mention {
                target: target.clone(),
                id: id.clone(),
                label: label.clone(),
            }),
            Block::Json { value } => Some(Part::Json {
                value: value.clone(),
            }),
            Block::MemoryRef(m) => Some(Part::MemoryRef {
                id: m.id.clone(),
                revision: m.revision,
                hash: m.hash.clone(),
            }),
            Block::Reasoning { .. } | Block::Unknown(_) => None,
        })
        .collect()
}
