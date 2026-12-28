// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Run a recorded session again from its own log.
//!
//! [`derive`] reads a log once, in order, and gives back what the person
//! did (the [`Step`]s), what the model answered to each request and what
//! each engine tool returned. [`rerun`] drives a fresh in-memory host with
//! that script, and [`normalise`] puts the two logs side by side without
//! the times and ids a run cannot reproduce.
//!
//! The log names its preset by id and version only, so a session re-runs
//! only on a built-in preset at the version it names.

mod drive;
mod normalise;
mod paced;
mod written;

pub use drive::{rerun, ReplayTool};
pub use normalise::{first_difference, normalise};

use crate::memory::scripted::{Events, REPLY, SUMMARY, TITLE};
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_tools::ToolDone;
use std::collections::BTreeMap;

/// One thing the driver does, in log order.
#[derive(Clone, Debug, PartialEq)]
// The start is the largest step; a box would change the public type.
#[allow(clippy::large_enum_variant)]
pub enum Step {
    /// Move the clock to this time; the first step sets where it starts.
    Clock(Millis),
    /// Create the session on the built-in preset its start names, with its
    /// profile and model.
    Create {
        /// The session's id in the log.
        session: SessionId,
        /// Its `session.start`.
        start: SessionStart,
    },
    /// The person sends a message.
    Send {
        /// The session.
        session: SessionId,
        /// What they wrote.
        content: Vec<Block>,
    },
    /// The person answers an approval.
    Decide {
        /// The session.
        session: SessionId,
        /// The approval, as the log names it.
        approval: ApprovalId,
        /// The decision as logged.
        decision: ApprovalDecision,
    },
    /// The person answers a question.
    Answer {
        /// The session.
        session: SessionId,
        /// The answer as logged.
        answer: Answer,
    },
    /// The person stops the turn.
    Cancel {
        /// The session.
        session: SessionId,
    },
    /// The app goes away or comes back.
    Client {
        /// The app.
        app: AppId,
        /// Whether it is there now.
        connected: bool,
    },
}

/// What a log says to do again.
#[derive(Clone, Debug, Default)]
pub struct Script {
    /// The driver's steps.
    pub steps: Vec<Step>,
    /// Model replies, one per request in the order the requests were made,
    /// each with its lane.
    pub replies: Vec<(String, Events)>,
    /// Engine tool results in call order, by tool name.
    pub results: Vec<(String, ToolDone)>,
    /// Every tool spec the log offered, each once.
    pub specs: Vec<ToolSpec>,
}

/// Why a log cannot be turned into a script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeriveError {
    /// The session's preset is not a built-in at the version its
    /// `session.start` names, so its text is not known.
    NoPresetText(SessionId),
    /// The session's class cannot be created by the host yet.
    Class(SessionId),
    /// An event is out of order; the 1-based line of the log file, the
    /// header being line 1.
    Order {
        /// The line.
        line: usize,
        /// What is wrong.
        what: String,
    },
    /// An event the driver cannot do again (a fork, say); its line.
    Unsupported {
        /// The line.
        line: usize,
        /// The event's type.
        what: String,
    },
}

impl std::fmt::Display for DeriveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPresetText(s) => write!(f, "{s}: its preset is not a built-in at that version"),
            Self::Class(s) => write!(f, "{s}: the host does not create sessions of its class"),
            Self::Order { line, what } => write!(f, "line {line}: {what}"),
            Self::Unsupported { line, what } => write!(f, "line {line}: {what} is not re-run"),
        }
    }
}

/// Whether `start` names a built-in preset at a version the harness ships.
pub fn known_preset(start: &SessionStart) -> bool {
    harness_preset::builtin(start.preset.id.as_str())
        .and_then(|(_, parsed)| parsed.preset)
        .is_some_and(|p| p.reference.version == start.preset.version)
}

/// A call seen in the log, and its result once it comes.
struct Open {
    session: SessionId,
    call: CallId,
    tool: String,
    replayed: bool,
    done: Option<ToolDone>,
    /// The call as reply text, should its result say it was written so.
    written: Option<written::Written>,
}

/// The script of a log, read once in order. Each `session.start` is a
/// [`Step::Create`]; each later time a [`Step::Clock`]; each `user` a
/// send; a decision or answer by a person a decide or answer; a cancelled
/// turn a cancel after the last step it completed; the app leaving and
/// coming back a client step. Each model request is one reply on the lane
/// of its step's purpose: an attempt's text then its logged error (a stall
/// or a stop hangs instead), or a reply's text cut as its stream was, its
/// calls, and `done` with the logged stop and usage. Each result of an
/// engine call whose input parsed is kept in call order, unless the loop
/// itself gave it (a refused input, an unknown tool, a denial). A call
/// whose result says it was written as reply text goes back into the
/// reply's text. A reply saved as it streamed is paced so the re-run
/// saves it at the same times.
pub fn derive(events: &[SessionEvent]) -> Result<Script, DeriveError> {
    let mut d = Deriving::default();
    for (n, e) in events.iter().enumerate() {
        d.event(n + 2, e)?;
    }
    let with_result = d.calls.iter_mut().filter(|c| c.done.is_some());
    let as_text = with_result.filter_map(|c| c.written.take());
    let names: Vec<String> = d.script.specs.iter().map(|s| s.name.clone()).collect();
    written::restore(&mut d.script.replies, as_text.collect(), &names);
    for (at, saved) in &d.saved {
        let events = &mut d.script.replies[*at].1;
        *events = paced::pace(std::mem::take(events), saved);
    }
    let results = d.calls.into_iter().filter(|c| c.replayed);
    d.script.results = results.filter_map(|c| Some((c.tool, c.done?))).collect();
    Ok(d.script)
}

#[derive(Default)]
struct Deriving {
    script: Script,
    last_at: Option<Millis>,
    /// Per step: the index in `replies` of its open request.
    open: BTreeMap<(SessionId, StepId), usize>,
    calls: Vec<Open>,
    /// Per index in `replies`: what the log saved of it as it streamed.
    saved: BTreeMap<usize, paced::Saved>,
    artifacts: Vec<ArtifactEvent>,
    /// Per session: the place in `steps` a cancel of its turn goes.
    cancel_at: BTreeMap<SessionId, usize>,
    awaiting: BTreeMap<SessionId, AppId>,
    apps: BTreeMap<SessionId, AppId>,
}

impl Deriving {
    fn event(&mut self, line: usize, e: &SessionEvent) -> Result<(), DeriveError> {
        let s = &e.session;
        // The clock starts at the first event and moves with the log.
        if self.last_at.is_none_or(|t| e.at > t) {
            self.script.steps.push(Step::Clock(e.at));
        }
        self.last_at = Some(self.last_at.map_or(e.at, |t| t.max(e.at)));
        match &e.event {
            Event::SessionStart(start) => {
                if start.class != SessionClass::Interactive {
                    return Err(DeriveError::Class(s.clone()));
                }
                if !known_preset(start) {
                    return Err(DeriveError::NoPresetText(s.clone()));
                }
                self.apps.insert(s.clone(), start.app.clone());
                self.script.steps.push(Step::Create {
                    session: s.clone(),
                    start: start.clone(),
                });
            }
            Event::Forked(_) | Event::Unknown(_) => {
                let what = e.event.type_name().to_owned();
                return Err(DeriveError::Unsupported { line, what });
            }
            Event::User(u) => self.script.steps.push(Step::Send {
                session: s.clone(),
                content: u.content.clone(),
            }),
            Event::TurnStart(_) | Event::StepEnd(_) => self.mark(s),
            Event::StepStart(st) => {
                let lane = match st.purpose {
                    Purpose::Title => TITLE,
                    Purpose::Summary => SUMMARY,
                    _ => REPLY,
                };
                self.request(e, lane);
                for spec in st.tools.iter().flatten() {
                    if !self.script.specs.iter().any(|k| k.name == spec.name) {
                        self.script.specs.push(spec.clone());
                    }
                }
            }
            Event::AssistantPartial(p) => {
                if let Some(at) = self.open_of(e) {
                    let saved = self.saved.entry(at).or_default();
                    saved.saves.push((e.at, p.content.clone()));
                }
            }
            Event::Attempt(a) => {
                self.ended(e, true);
                self.attempt(e, a)
            }
            Event::Assistant(a) => {
                self.ended(e, false);
                self.assistant(e, a)
            }
            Event::ToolCall(c) => self.call(e, c),
            Event::Artifact(a) => self.artifacts.push(a.clone()),
            Event::ToolResult(r) => self.result(line, s, r)?,
            Event::ApprovalDecision(d) if d.by.scope != DeciderScope::Host => {
                self.script.steps.push(Step::Decide {
                    session: s.clone(),
                    approval: d.approval.clone(),
                    decision: d.clone(),
                })
            }
            Event::Answer(a) if a.by.scope != DeciderScope::Host => {
                self.script.steps.push(Step::Answer {
                    session: s.clone(),
                    answer: a.clone(),
                })
            }
            Event::TurnEnd(t) if t.stop == TurnStop::Cancelled => {
                let at = self.cancel_at.get(s).copied();
                let at = at.unwrap_or(self.script.steps.len());
                let cancel = Step::Cancel { session: s.clone() };
                self.script.steps.insert(at, cancel);
            }
            Event::SessionStatus(st) => self.status(s, &st.status),
            _ => {}
        }
        Ok(())
    }

    /// A cancel of this session's turn goes after what is done so far.
    fn mark(&mut self, s: &SessionId) {
        self.cancel_at.insert(s.clone(), self.script.steps.len());
    }

    /// A new model request of `e`'s step, on `lane`.
    fn request(&mut self, e: &SessionEvent, lane: &str) {
        let Some(step) = e.step.clone() else { return };
        self.script.replies.push((lane.to_owned(), Vec::new()));
        let at = self.script.replies.len() - 1;
        self.open.insert((e.session.clone(), step), at);
    }

    /// The index in `replies` of `e`'s open request.
    fn open_of(&self, e: &SessionEvent) -> Option<usize> {
        let key = (e.session.clone(), e.step.clone()?);
        self.open.get(&key).copied()
    }

    fn reply_of(&mut self, e: &SessionEvent) -> Option<&mut Events> {
        let at = self.open_of(e)?;
        self.script.replies.get_mut(at).map(|(_, ev)| ev)
    }

    /// The request of `e`, an `assistant` or (`attempt`) an `attempt`,
    /// ended now: a reply saved as it streamed ends at this time.
    fn ended(&mut self, e: &SessionEvent, attempt: bool) {
        let saved = self.open_of(e).and_then(|at| self.saved.get_mut(&at));
        if let Some(saved) = saved {
            saved.end = e.at;
            saved.split = attempt;
        }
    }

    fn lane_of(&self, e: &SessionEvent) -> String {
        let lane = self.open_of(e).and_then(|n| self.script.replies.get(n));
        lane.map_or(REPLY.to_owned(), |(l, _)| l.clone())
    }

    /// A failed, cancelled or refused request: its reply, then the next
    /// request of the same step when the loop retries in it.
    fn attempt(&mut self, e: &SessionEvent, a: &Attempt) {
        let mut events = blocks(&a.content);
        let mut hang = false;
        match (&a.outcome, &a.error) {
            (AttemptOutcome::Refused, _) => {
                let refusal = events.pop().and_then(|ev| match ev {
                    Ok(ModelEvent::Text(t)) => Some(t),
                    _ => None,
                });
                events.push(Ok(ModelEvent::Refusal(refusal.unwrap_or_default())));
                let usage = a.usage.unwrap_or_default();
                let stop = ModelStop::End;
                events.push(Ok(ModelEvent::Done { stop, usage }));
            }
            // An empty reply the loop asked for again: what it held, done.
            (AttemptOutcome::Error, Some(err)) if err.code == runtime::errors::MODEL_EMPTY => {
                let usage = a.usage.unwrap_or_default();
                let stop = ModelStop::End;
                events.push(Ok(ModelEvent::Done { stop, usage }));
            }
            (AttemptOutcome::Error, Some(err)) if err.code != runtime::errors::MODEL_TIMEOUT => {
                events.extend(a.usage.map(|u| Ok(ModelEvent::Usage(u))));
                events.push(Err(err.clone()));
            }
            // A stall the hang timer sealed, or a stop by the person.
            _ => hang = true,
        }
        if hang {
            // What the request reported before it was stopped.
            events.extend(a.usage.map(|u| Ok(ModelEvent::Usage(u))));
            events.push(Err(ErrorInfo::new(drive::HANG, "held until sealed")));
        }
        if let Some(reply) = self.reply_of(e) {
            *reply = events;
        }
        // A step that overflowed the context asks again in a new step,
        // whose own start opens its request.
        let code = a.error.as_ref().map(|e| e.code.as_str());
        if a.will_retry && code != Some(runtime::errors::CONTEXT_OVERFLOW) {
            let lane = self.lane_of(e);
            self.request(e, &lane);
        }
    }

    fn assistant(&mut self, e: &SessionEvent, a: &Assistant) {
        let mut events = streamed(a);
        let stop = match a.stop {
            StopReason::ToolUse => ModelStop::ToolUse,
            StopReason::MaxTokens => ModelStop::MaxTokens,
            _ => ModelStop::End,
        };
        let usage = a.usage.unwrap_or_default();
        events.push(Ok(ModelEvent::Done { stop, usage }));
        if let Some(reply) = self.reply_of(e) {
            *reply = events;
        }
    }

    fn call(&mut self, e: &SessionEvent, c: &ToolCall) {
        let input = c.input_raw.clone().unwrap_or_else(|| compact(&c.input));
        let call = ModelEvent::ToolCall {
            tool: c.tool.clone(),
            input,
        };
        let mut written = None;
        let reply = e
            .step
            .clone()
            .and_then(|st| self.open.get(&(e.session.clone(), st)));
        if let Some(r) = reply.copied() {
            let reply = &mut self.script.replies[r].1;
            // Calls go before the reply's last event, its `Done`.
            let at = reply.len().saturating_sub(1);
            reply.insert(at, Ok(call));
            written = Some(written::Written::new(r, at, c));
        }
        // A tool runs only for an engine call whose input parsed.
        let replayed = c.kind == ToolKind::Engine && c.input_raw.is_none();
        self.calls.push(Open {
            session: e.session.clone(),
            call: c.call.clone(),
            tool: c.tool.clone(),
            replayed,
            done: None,
            written,
        });
    }

    fn result(&mut self, line: usize, s: &SessionId, r: &ToolResult) -> Result<(), DeriveError> {
        let found = self
            .calls
            .iter_mut()
            .rev()
            .find(|c| &c.session == s && c.call == r.call);
        let Some(open) = found else {
            let what = "result before call".to_owned();
            return Err(DeriveError::Order { line, what });
        };
        // Results the loop gives without running the tool.
        let by_loop = [
            "tool.input",
            "tool.unknown",
            runtime::errors::TOOL_TOO_MANY,
            runtime::errors::TOOL_CUT_OFF,
        ];
        let repaired = r.meta.as_ref().and_then(|m| m.get("repaired"));
        if repaired.and_then(Value::as_str) != Some(harness_tools::repair::REPAIRED) {
            open.written = None;
        }
        let code = r.error.as_ref().map(|e| e.code.as_str());
        if r.outcome == ToolOutcome::Denied || code.is_some_and(|c| by_loop.contains(&c)) {
            open.replayed = false;
        }
        let (mine, others) = std::mem::take(&mut self.artifacts)
            .into_iter()
            .partition(|a| a.call.as_ref() == Some(&r.call));
        self.artifacts = others;
        open.done = Some(ToolDone {
            outcome: r.outcome.clone(),
            content: r.content.clone(),
            error: r.error.clone(),
            truncated: r.truncated,
            artifacts: mine,
            meta: r.meta.clone(),
            memory: Vec::new(),
        });
        Ok(())
    }

    fn status(&mut self, s: &SessionId, status: &Status) {
        let app = self.apps.get(s).cloned().unwrap_or_else(|| AppId::from(""));
        match status {
            Status::AwaitingClient => {
                self.awaiting.insert(s.clone(), app.clone());
                let connected = false;
                self.script.steps.push(Step::Client { app, connected });
            }
            _ if self.awaiting.remove(s).is_some() => {
                let connected = true;
                self.script.steps.push(Step::Client { app, connected });
            }
            _ => {}
        }
    }
}

/// The model events of an attempt's blocks, one per block.
fn blocks(content: &[Block]) -> Events {
    content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(Ok(ModelEvent::Text(text.clone()))),
            Block::Reasoning { text, .. } => Some(Ok(ModelEvent::Reasoning(text.clone()))),
            _ => None,
        })
        .collect()
}

/// The model events of a reply, cut as its stream was: one per chunk when
/// the chunks cover the text, else one per block.
fn streamed(a: &Assistant) -> Events {
    let mut out = Vec::new();
    let mut used = vec![0usize; a.content.len()];
    for Chunk(block, len, _) in &a.stream {
        let (b, len) = (*block as usize, *len as usize);
        let Some(text) = a.content.get(b).and_then(text_of) else {
            return blocks(&a.content);
        };
        let Some(piece) = text.get(used[b]..used[b] + len) else {
            return blocks(&a.content);
        };
        used[b] += len;
        out.push(Ok(match a.content[b] {
            Block::Reasoning { .. } => ModelEvent::Reasoning(piece.to_owned()),
            _ => ModelEvent::Text(piece.to_owned()),
        }));
    }
    let whole = a
        .content
        .iter()
        .zip(&used)
        .all(|(b, n)| text_of(b).is_none_or(|t| t.len() == *n));
    match whole {
        true => out,
        false => blocks(&a.content),
    }
}

fn text_of(b: &Block) -> Option<&str> {
    match b {
        Block::Text { text } | Block::Reasoning { text, .. } => Some(text),
        _ => None,
    }
}

/// A value as compact JSON.
fn compact(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}
