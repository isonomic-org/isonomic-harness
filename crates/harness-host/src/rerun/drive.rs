// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The driver of a re-run: a fresh in-memory host, a strict scripted
//! model loaded with the log's replies, and tools that give back the log's
//! results.

use super::{Script, Step};
use crate::exec::{lock, ManualClock};
use crate::memory::scripted::{Events, Reply, ScriptedModel};
use crate::memory::{memory_config, MemoryHost};
use crate::types::*;
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

/// The code that ends a derived reply which never ends by itself: a stall
/// the hang timer seals, or a reply the person stops. The driver queues
/// the events before it as a reply that then hangs.
pub(crate) const HANG: &str = "rerun.hang";

/// Results by tool name, in call order.
type Results = Arc<Mutex<BTreeMap<String, VecDeque<ToolDone>>>>;

/// An engine tool that gives back, call by call, the results its name has
/// in the log, under the spec the log offered.
pub struct ReplayTool {
    spec: ToolSpec,
    results: Results,
}

impl ReplayTool {
    /// A tool with this spec, answering from `results`.
    fn new(spec: ToolSpec, results: Results) -> Self {
        Self { spec, results }
    }
}

impl Tool for ReplayTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call<'a>(&'a self, _input: &'a Value, _cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        let next = lock(&self.results)
            .get_mut(&self.spec.name)
            .and_then(VecDeque::pop_front);
        let done = next.unwrap_or_else(|| {
            let msg = "The log holds no more results of this tool.";
            ToolDone::error("rerun.no_result", msg)
        });
        ready(ToolOutput::Done(done))
    }
}

/// A derived reply as the scripted model takes it: paced when it was
/// saved while it streamed (`rerun/paced.rs`).
fn reply(mut events: Events) -> Reply {
    let hangs = matches!(events.last(), Some(Err(e)) if e.code == HANG);
    if hangs {
        events.pop();
    }
    match (super::paced::timed(events), hangs) {
        (Ok(events), hangs) => Reply::Paced { events, hangs },
        (Err(events), true) => Reply::Hang(events),
        (Err(events), false) => Reply::Events(events),
    }
}

/// Run the script on a fresh memory host with a strict scripted model and
/// replay tools, and give back every session's log in creation order. A
/// reply left over at the end is an error.
pub fn rerun(script: Script) -> Result<Vec<SessionEvent>, String> {
    let start = match script.steps.first() {
        Some(Step::Clock(at)) => *at,
        _ => return Err("the script does not start with the clock".into()),
    };
    let profile = script.steps.iter().find_map(|s| match s {
        Step::Create { start, .. } => Some(start.profile.clone()),
        _ => None,
    });
    let model = Arc::new(ScriptedModel::default());
    model.strict();
    for (lane, events) in script.replies {
        model.push_on(&lane, reply(events));
    }
    let results: Results = Arc::default();
    for (tool, done) in script.results {
        lock(&results).entry(tool).or_default().push_back(done);
    }
    let mut cfg = memory_config();
    // A log written before the revision-4 start fields is written again
    // without them.
    cfg.start_fields = script.steps.iter().any(|s| match s {
        Step::Create { start, .. } => start.outside_frame,
        _ => false,
    });
    cfg.tools = script
        .specs
        .into_iter()
        .filter(|s| s.kind == ToolKind::Engine && s.scope.is_none())
        .map(|s| Arc::new(ReplayTool::new(s, results.clone())) as Arc<dyn Tool>)
        .collect();
    let mh = MemoryHost::builder()
        .config(cfg)
        .profile(profile.flatten())
        .clock(Arc::new(ManualClock::new(start)))
        .model(model)
        .build();
    let mut d = Driver {
        mh,
        ids: BTreeMap::new(),
        order: Vec::new(),
    };
    for step in script.steps {
        d.step(step)?;
        d.mh.run();
    }
    d.mh.model
        .finish()
        .map_err(|left| format!("replies left: {left}"))?;
    Ok(d.order.iter().flat_map(|id| d.mh.log(id)).collect())
}

struct Driver {
    mh: MemoryHost,
    /// The log's session ids, to the host's.
    ids: BTreeMap<SessionId, (SessionId, Caller)>,
    order: Vec<SessionId>,
}

impl Driver {
    fn session(&self, s: &SessionId) -> Result<(SessionId, Caller), String> {
        self.ids
            .get(s)
            .cloned()
            .ok_or_else(|| format!("{s} was not created"))
    }

    fn step(&mut self, step: Step) -> Result<(), String> {
        let host = self.mh.host.clone();
        let fail = |what: &str, e: HostError| format!("{what}: {e:?}");
        match step {
            Step::Clock(at) => {
                // The clock stops at each wake on the way, as time does: a
                // retry asks again at the time it waited for.
                loop {
                    let now = self.mh.clock.now_ms();
                    let wake = self.mh.next_wake().filter(|w| *w > now && *w < at);
                    match wake {
                        Some(w) => self.mh.advance(w - now),
                        None if at > now => break self.mh.advance(at - now),
                        None => break,
                    }
                }
            }
            Step::Create { session, start } => {
                let token = self.mh.app_token(start.app.as_str(), AppKind::FirstParty);
                let caller = self.mh.caller(&token);
                let opts = CreateOptions {
                    model: start.model.clone(),
                    limits: start.limits.map(harness_policy::Limits::from),
                    components: start.components.clone(),
                    ..CreateOptions::default()
                };
                let made = host.create_session(&caller, &start.preset.id, opts);
                let id = self.mh.block_on(made).map_err(|e| fail("create", e))?;
                self.order.push(id.clone());
                self.ids.insert(session, (id, caller));
            }
            Step::Send { session, content } => {
                let (id, caller) = self.session(&session)?;
                let input = Input {
                    content,
                    client_ref: None,
                    user_action: None,
                    screen: false,
                };
                let sent = host.send(&caller, &id, input);
                self.mh.block_on(sent).map_err(|e| fail("send", e))?;
            }
            Step::Decide {
                session, decision, ..
            } => {
                let (id, caller) = self.session(&session)?;
                let pending = self.mh.block_on(host.list_approvals(&caller));
                let pending = pending.map_err(|e| fail("approvals", e))?;
                let Some(open) = pending.iter().find(|p| p.session == id) else {
                    return Err(format!("{session}: no approval is pending"));
                };
                let approval = open.request.approval.clone();
                let token = self.mh.user_action(&caller, &id, &approval);
                let input = match (&decision.answer, &decision.decision) {
                    (Some(words), _) => DecisionInput::Text(words.clone()),
                    (None, Decision::Allow) => DecisionInput::Allow,
                    (None, _) => DecisionInput::Deny,
                };
                let remember = decision.remember.clone();
                let decided =
                    host.decide_approval(&caller, &id, &approval, input, remember, Some(token));
                self.mh.block_on(decided).map_err(|e| fail("decide", e))?;
            }
            Step::Answer { session, answer } => {
                let (id, caller) = self.session(&session)?;
                let token = self.mh.answer_action(&caller, &id, &answer.question);
                let input = AnswerInput {
                    selected: answer.selected,
                    text: answer.text,
                    skipped: answer.skipped,
                };
                let answered =
                    host.answer_question(&caller, &id, &answer.question, input, Some(token));
                self.mh.block_on(answered).map_err(|e| fail("answer", e))?;
            }
            Step::Cancel { session } => {
                let (id, caller) = self.session(&session)?;
                let stopped = host.cancel(&caller, &id);
                self.mh.block_on(stopped).map_err(|e| fail("cancel", e))?;
            }
            Step::Client { app, connected } => match connected {
                true => self.mh.reconnect(app.as_str()),
                false => self.mh.disconnect(app.as_str()),
            },
        }
        Ok(())
    }
}
