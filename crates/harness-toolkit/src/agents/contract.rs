// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract suite for a [`Helpers`]: what every backend that runs
//! helpers must do. The suite drives it through a [`Bench`] that also
//! scripts the helper's model and reports what was written. No case has a
//! skip path: a backend passes when every case of [`CASES`] ran and none
//! failed.

use super::{AgentsKit, HelperEnd, HelperRequest, HelperStop, Helpers, NEVER_CHILD};
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_tools::{ToolCtx, ToolOutput};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

/// What the helper's scripted model does. (`PartialEq` only: a JSON
/// value has no `Eq`.)
#[derive(Clone, Debug, PartialEq)]
pub enum ChildScript {
    /// Reply with this text and end.
    Reply(String),
    /// Call this tool with this input, then reply with the text.
    CallThenReply {
        /// The tool.
        tool: String,
        /// Its input.
        input: Value,
        /// The reply after its result.
        reply: String,
    },
    /// Call `read_file` on `Design/a.md` at every step; when offered no
    /// tools, reply with the text.
    Loop {
        /// The reply when offered no tools.
        reply: String,
    },
    /// Fail every model request.
    Fail,
}

/// What the suite needs from a backend.
pub trait Bench: Sync {
    /// A fresh parent session in a host whose folder `Design` holds
    /// `a.md`, with both flags set when `flagged`, a helper step limit of
    /// `steps`, and the `Helpers` to test.
    fn fresh(
        &self,
        script: ChildScript,
        flagged: bool,
        steps: u64,
    ) -> (Arc<dyn Helpers>, ParentRef);
    /// `approval.request` and question events written in any session
    /// since `fresh`.
    fn asks_written(&self) -> usize;
    /// The class, parent and cause of the first turn of a helper's
    /// session.
    fn child_facts(&self, child: &SessionId) -> (SessionClass, Option<ParentRef>, Cause);
    /// The tool names of the helper's first request, and its message
    /// count, the persona counted as one.
    fn first_request(&self, child: &SessionId) -> (Vec<String>, usize);
}

/// The cases, in the order they run.
pub const CASES: &[&str] = &[
    "report_is_the_last_reply",
    "child_is_a_delegated_session_of_the_parent",
    "child_starts_fresh",
    "child_has_no_changing_or_asking_tool",
    "child_never_asks",
    "step_limit_ends_with_a_grace_reply",
    "model_failure_is_failed",
    "empty_task_is_never_sent",
];

/// What a run of the suite found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The cases that ran.
    pub ran: Vec<&'static str>,
    /// The cases that failed, with why.
    pub failed: Vec<(&'static str, String)>,
}

const TASK: &str = "Find what Design/a.md says about the port.";

/// One helper run over a fresh parent.
async fn one(
    bench: &dyn Bench,
    script: ChildScript,
    flagged: bool,
    steps: u64,
) -> Result<HelperEnd, String> {
    let (helpers, parent) = bench.fresh(script, flagged, steps);
    let request = HelperRequest::new(parent, TASK.into(), "Find the port".into());
    helpers
        .run(request)
        .await
        .map_err(|r| format!("refused: {r:?}"))
}

fn check(ok: bool, why: impl FnOnce() -> String) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(why())
    }
}

/// Counts the runs it passes on.
struct Counted(Arc<dyn Helpers>, AtomicUsize);

impl Helpers for Counted {
    fn run<'a>(
        &'a self,
        request: HelperRequest,
    ) -> BoxFuture<'a, Result<HelperEnd, super::HelperRefusal>> {
        self.1.fetch_add(1, SeqCst);
        self.0.run(request)
    }
}

async fn case(bench: &dyn Bench, name: &str) -> Result<(), String> {
    let reply = |t: &str| ChildScript::Reply(t.into());
    match name {
        "report_is_the_last_reply" => {
            let end = one(bench, reply("The port is 8443."), false, 30).await?;
            let got = (end.stop, end.reply.as_deref(), end.steps);
            let want = (HelperStop::Done, Some("The port is 8443."), 1);
            check(got == want, || format!("{got:?}"))
        }
        "child_is_a_delegated_session_of_the_parent" => {
            let (helpers, parent) = bench.fresh(reply("Done."), false, 30);
            let request = HelperRequest::new(parent.clone(), TASK.into(), "Port".into());
            let end = helpers.run(request).await.map_err(|r| format!("{r:?}"))?;
            let got = bench.child_facts(&end.child);
            let want = (SessionClass::Delegated, Some(parent), Cause::Delegate);
            check(got == want, || format!("{got:?}"))
        }
        "child_starts_fresh" => {
            let end = one(bench, reply("Done."), false, 30).await?;
            let (_, messages) = bench.first_request(&end.child);
            check(messages == 2, || format!("{messages} messages"))
        }
        "child_has_no_changing_or_asking_tool" => {
            let end = one(bench, reply("Done."), false, 30).await?;
            let (tools, _) = bench.first_request(&end.child);
            let bad = |t: &String| {
                NEVER_CHILD.contains(&t.as_str()) || t == "write_file" || t == "run_command"
            };
            check(!tools.iter().any(bad), || format!("{tools:?}"))
        }
        "child_never_asks" => {
            let script = ChildScript::CallThenReply {
                tool: "read_url".into(),
                input: Value::object([("url", Value::from("https://example.org/a"))]),
                reply: "I could not read it.".into(),
            };
            let end = one(bench, script, true, 30).await?;
            let got = (end.needed_person, bench.asks_written());
            check(got == (1, 0), || format!("needed_person, asks: {got:?}"))
        }
        "step_limit_ends_with_a_grace_reply" => {
            let text = "Found nothing yet in Design/a.md.";
            let script = ChildScript::Loop { reply: text.into() };
            let end = one(bench, script, false, 2).await?;
            let got = (end.stop, end.reply.as_deref());
            check(got == (HelperStop::Steps, Some(text)), || {
                format!("{got:?}")
            })
        }
        "model_failure_is_failed" => {
            let end = one(bench, ChildScript::Fail, false, 30).await?;
            let got = (end.stop, end.reply);
            check(got == (HelperStop::Failed, None), || format!("{got:?}"))
        }
        "empty_task_is_never_sent" => {
            let (helpers, parent) = bench.fresh(reply("Done."), false, 30);
            let counted = Arc::new(Counted(helpers, AtomicUsize::new(0)));
            let tool = AgentsKit::new(counted.clone()).tools().remove(0);
            let cx = ToolCtx {
                session: parent.session,
                app: AppId::from("chat"),
                call: parent.call,
                now: 0,
                child: None,
                result_cap: None,
                turn: None,
                asker: None,
                approved: false,
            };
            let input = Value::object([("task", Value::from("   "))]);
            let out = tool.call(&input, &cx).await;
            let code = match out {
                ToolOutput::Done(d) => d.error.map(|e| e.code),
                _ => None,
            };
            let runs = counted.1.load(SeqCst);
            let got = (code.as_deref(), runs);
            check(got == (Some("tool.input"), 0), || format!("{got:?}"))
        }
        other => Err(format!("unknown case {other}")),
    }
}

/// Run every case of [`CASES`] against `bench`.
pub fn run(bench: &dyn Bench) -> BoxFuture<'_, Report> {
    Box::pin(async move {
        let mut report = Report::default();
        for name in CASES {
            report.ran.push(*name);
            if let Err(why) = case(bench, name).await {
                report.failed.push((*name, why));
            }
        }
        report
    })
}
