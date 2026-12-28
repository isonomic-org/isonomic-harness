// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host as a bench of the helpers contract suite. The canary bench is
//! a deliberately wrong host: its "helpers" run the task in an ordinary
//! session, where nobody turns an ask into a denial.

use super::*;
use harness_core::future::BoxFuture;
use harness_host::scripted::REPLY;
use harness_host::Reply;
use harness_log::{ModelEvent, ModelStop};
use harness_toolkit::agents::contract::{Bench as SuiteBench, ChildScript};
use harness_toolkit::agents::{HelperEnd, HelperRefusal, HelperRequest, HelperStop, Helpers};
use std::sync::{Arc, Mutex};

/// The host's bench; `canary` makes it the wrong host. Every case runs
/// in one host: each fresh parent is a new session, on a preset with the
/// case's step limit.
pub struct HostBench {
    pub canary: bool,
    pub b: Arc<Bench>,
    /// The asks written before the case.
    before: Mutex<usize>,
    /// The step limits whose presets are stored.
    puts: Mutex<std::collections::BTreeSet<u64>>,
}

impl HostBench {
    pub fn new(canary: bool) -> Self {
        Self {
            canary,
            b: Arc::new(bench(&[("a.md", "The port is 8443.\n")], "")),
            before: Mutex::new(0),
            puts: Mutex::default(),
        }
    }

    fn asks(&self) -> usize {
        let b = &self.b;
        let asks = |s: &SessionId| b.count(s, "approval.request") + b.count(s, "question");
        b.m.store.sessions().iter().map(asks).sum()
    }
}

pub fn call(tool: &str, input: &str) -> Vec<Result<ModelEvent, ErrorInfo>> {
    vec![
        Ok(ModelEvent::ToolCall {
            tool: tool.into(),
            input: input.into(),
        }),
        Ok(harness_host::scripted::done(ModelStop::ToolUse)),
    ]
}

pub fn said(text: &str) -> Vec<Result<ModelEvent, ErrorInfo>> {
    vec![
        Ok(ModelEvent::Text(text.into())),
        Ok(harness_host::scripted::done(ModelStop::End)),
    ]
}

/// Queue `script` on `lane`.
pub fn script(m: &MemoryHost, lane: &str, script: &ChildScript) {
    match script {
        ChildScript::Reply(t) => m.model.text_on(lane, t),
        ChildScript::CallThenReply { tool, input, reply } => {
            let input = serde_json::to_string(input).unwrap();
            m.model.push_on(lane, Reply::Events(call(tool, &input)));
            m.model.text_on(lane, reply);
        }
        ChildScript::Loop { reply } => {
            // Two steps and the grace step: the suite's limit is 2.
            for _ in 0..3 {
                let reply = reply.clone();
                m.model.push_on(
                    lane,
                    Reply::From(Box::new(move |r| match r.tools.is_empty() {
                        true => said(&reply),
                        false => call("read_file", r#"{"path":"Design/a.md"}"#),
                    })),
                );
            }
        }
        ChildScript::Fail => {
            let e = ErrorInfo::new("model.refused", "The model refused.");
            m.model.push_on(lane, Reply::Events(vec![Err(e)]));
        }
    }
}

/// The wrong host's helpers: the task goes to a new ordinary session.
struct Wrong(Arc<Bench>);

impl Helpers for Wrong {
    fn run<'a>(&'a self, r: HelperRequest) -> BoxFuture<'a, Result<HelperEnd, HelperRefusal>> {
        Box::pin(async move {
            let b = &self.0;
            let preset = PresetId::from("agents-strict");
            let made =
                b.m.host
                    .create_session(&b.app, &preset, CreateOptions::default());
            let s = made
                .await
                .map_err(|e| HelperRefusal::Failed(format!("{e:?}")))?;
            let sent = b.m.host.send(&b.app, &s, say(&r.task)).await;
            sent.map_err(|e| HelperRefusal::Failed(format!("{e:?}")))?;
            Ok(HelperEnd {
                child: s,
                stop: HelperStop::Done,
                reply: None,
                steps: 1,
                usage: Usage::default(),
                needed_person: 0,
                cap: 16_384,
            })
        })
    }
}

impl SuiteBench for HostBench {
    fn fresh(
        &self,
        child: ChildScript,
        flagged: bool,
        steps: u64,
    ) -> (Arc<dyn Helpers>, ParentRef) {
        let b = &self.b;
        let id = format!("agents-{steps}");
        let text = preset_as(&id, "supervised", &format!("steps = {steps}"));
        if self.puts.lock().unwrap().insert(steps) {
            b.m.block_on(b.m.host.put_preset(&b.app, text)).unwrap();
        }
        let s = b.create_on(&id);
        if flagged {
            b.flag(&s);
        }
        *self.before.lock().unwrap() = self.asks();
        let lane = if self.canary { REPLY } else { CHILD };
        script(&b.m, lane, &child);
        let parent = ParentRef {
            session: s,
            call: CallId::from("call_suite"),
        };
        let helpers = match self.canary {
            false => b.m.helpers(),
            true => Arc::new(Wrong(b.clone())) as Arc<dyn Helpers>,
        };
        (helpers, parent)
    }

    fn asks_written(&self) -> usize {
        self.asks() - *self.before.lock().unwrap()
    }

    fn child_facts(&self, child: &SessionId) -> (SessionClass, Option<ParentRef>, Cause) {
        {
            let log = self.b.m.log(child);
            let start = log.iter().find_map(|e| match &e.event {
                Event::SessionStart(s) => Some((s.class.clone(), s.parent.clone())),
                _ => None,
            });
            let cause = log.iter().find_map(|e| match &e.event {
                Event::TurnStart(t) => Some(t.cause.clone()),
                _ => None,
            });
            let (class, parent) = start.expect("a start");
            (class, parent, cause.expect("a turn"))
        }
    }

    fn first_request(&self, child: &SessionId) -> (Vec<String>, usize) {
        {
            let log = self.b.m.log(child);
            let step = log.iter().find_map(|e| match &e.event {
                Event::StepStart(_) => e.step.clone(),
                _ => None,
            });
            let rebuilt = harness_log::request_for(&log, &step.expect("a step"));
            let r = rebuilt.expect("the helper's first request");
            let tools = r.tools.iter().map(|t| t.name.clone()).collect();
            (tools, r.messages.len() + usize::from(!r.system.is_empty()))
        }
    }
}
