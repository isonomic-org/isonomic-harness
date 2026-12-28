// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `agents` kit (`docs/agents.md`): one tool, `delegate_task`, that
//! hands one self-contained reading task to a helper session and returns
//! its report. The host runs helpers behind [`Helpers`]; the kit checks
//! the input, asks for a helper and writes the report.

mod child;
pub mod contract;
mod fake;
mod report;

pub use child::{child_tools, NEVER_CHILD};
pub use fake::FakeHelpers;
pub use report::{
    code, first_line, refusal, report, report_cap, ACCOUNT_LINE, NO_REPORT, REPORT_FLOOR,
};

use harness_core::access::{Access, Scope};
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::agents::{AGENTS_SPECS, TASK_MAX_CHARS, TITLE_MAX_CHARS};
use harness_core::*;
use harness_tools::{Kit, Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// How long a `delegate_task` call waits: the longest wall time a preset
/// may give a helper (7,200 s), and a minute for its grace step.
const HELPER_WAIT_MS: u64 = 7_260_000;

/// One task for a helper.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct HelperRequest {
    /// The delegating session and call.
    pub parent: ParentRef,
    /// The task, trimmed, 1 to `TASK_MAX_CHARS` characters.
    pub task: String,
    /// For the person's view, at most `TITLE_MAX_CHARS` characters.
    pub title: String,
}

impl HelperRequest {
    /// A request; the caller has checked the task and the title.
    pub fn new(parent: ParentRef, task: String, title: String) -> Self {
        Self {
            parent,
            task,
            title,
        }
    }
}

/// How a helper ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperStop {
    /// Its turn ended normally.
    Done,
    /// It reached its token limit.
    Tokens,
    /// It reached its step limit.
    Steps,
    /// It reached its wall-time limit.
    Wall,
    /// The parent's turn or call was cancelled, or the app restarted.
    Cancelled,
    /// The person stopped this helper.
    Stopped,
    /// A model or service failure.
    Failed,
}

impl HelperStop {
    /// `done`, `tokens`, `steps`, `wall`, `cancelled`, `stopped`, `failed`.
    pub fn as_str(&self) -> &'static str {
        match self {
            HelperStop::Done => "done",
            HelperStop::Tokens => "tokens",
            HelperStop::Steps => "steps",
            HelperStop::Wall => "wall",
            HelperStop::Cancelled => "cancelled",
            HelperStop::Stopped => "stopped",
            HelperStop::Failed => "failed",
        }
    }
}

/// What a finished helper hands back.
#[derive(Clone, Debug, PartialEq)]
pub struct HelperEnd {
    /// The helper's session.
    pub child: SessionId,
    /// How it ended.
    pub stop: HelperStop,
    /// The text of its last reply, if it made one.
    pub reply: Option<String>,
    /// Model steps it took.
    pub steps: u64,
    /// What its requests used.
    pub usage: Usage,
    /// Calls denied because they needed the person.
    pub needed_person: u32,
    /// The report cap in bytes, computed by the host when the helper ended.
    pub cap: usize,
}

/// Why no helper started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperRefusal {
    /// Delegation is off for this session.
    Off,
    /// The helper would be deeper than allowed.
    TooDeep {
        /// The depth limit.
        max: u32,
    },
    /// As many helpers as allowed are running in the tree.
    TooMany {
        /// Helpers allowed at once.
        max: u32,
    },
    /// The turn started as many helpers as it may.
    Limit {
        /// Helpers allowed per turn.
        max: u32,
    },
    /// The helper could not be created.
    Failed(String),
}

/// Runs helpers. The host implements it; [`FakeHelpers`] is the scripted
/// one.
pub trait Helpers: Send + Sync {
    /// Start a helper and wait for its turn to end.
    fn run<'a>(&'a self, request: HelperRequest)
        -> BoxFuture<'a, Result<HelperEnd, HelperRefusal>>;
}

/// The kit `agents`: one tool, `delegate_task`.
pub struct AgentsKit {
    helpers: Arc<dyn Helpers>,
}

impl AgentsKit {
    /// The kit over `helpers`.
    pub fn new(helpers: Arc<dyn Helpers>) -> Arc<Self> {
        Arc::new(Self { helpers })
    }

    /// Its one tool.
    pub fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        vec![Arc::new(Delegate { kit: self.clone() })]
    }
}

impl Kit for AgentsKit {
    fn name(&self) -> &'static str {
        "agents"
    }

    fn tools(
        &self,
        _app: &AppId,
        _session: &SessionId,
        _class: &SessionClass,
    ) -> Vec<Arc<dyn Tool>> {
        let helpers = self.helpers.clone();
        vec![Arc::new(Delegate {
            kit: Arc::new(AgentsKit { helpers }),
        })]
    }

    fn forget<'a>(&'a self, _sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        ready(Ok(()))
    }
}

/// `delegate_task`.
struct Delegate {
    kit: Arc<AgentsKit>,
}

/// The task and title of a call, or the input error.
fn task_of(input: &Value) -> Result<(String, String), String> {
    let task = input.get("task").and_then(Value::as_str).map(str::trim);
    let task = task
        .filter(|t| !t.is_empty())
        .ok_or("delegate_task needs a `task`.")?;
    let n = task.chars().count();
    if n > TASK_MAX_CHARS {
        return Err(format!(
            "task is at most 8,000 characters; this is {}.",
            group(n)
        ));
    }
    let title = input.get("title").and_then(Value::as_str).map(str::trim);
    let title = match title.filter(|t| !t.is_empty()) {
        Some(t) => t,
        None => task.lines().next().unwrap_or_default().trim(),
    };
    let title: String = title.chars().take(TITLE_MAX_CHARS).collect();
    Ok((task.to_owned(), title))
}

/// A count with a comma between thousands.
fn group(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(d);
    }
    out
}

impl Tool for Delegate {
    fn spec(&self) -> ToolSpec {
        AGENTS_SPECS[0].tool_spec()
    }

    fn kit(&self) -> Option<offer::KitMember> {
        Some(AGENTS_SPECS[0].member())
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        _cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        let task = input
            .get("task")
            .and_then(Value::as_str)
            .unwrap_or_default();
        Some(ready(Ok(Access {
            sensitive: false,
            scope: Scope {
                kind: ScopeKind::Session,
                id: "self".into(),
                label: "This conversation".into(),
            },
            preview: vec![
                access::PreviewItem::new("Task", task.trim()),
                access::PreviewItem::new(
                    "Note",
                    "The helper can read what this conversation can read. It cannot change anything.",
                ),
            ],
            reversible: true,
            remember: Remember::Once,
            confined: false,
            effects: None,
            also: Vec::new(),
            adds: Vec::new(),
        })))
    }

    /// A helper ends at its own wall time, at most two hours, then gets
    /// its grace step: the call waits that long.
    fn timeout_ms(&self, _input: &Value, _cx: &ToolCtx) -> Option<u64> {
        Some(HELPER_WAIT_MS)
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let (task, title) = match task_of(input) {
                Ok(pair) => pair,
                Err(msg) => return ToolOutput::Done(ToolDone::error("tool.input", &msg)),
            };
            let parent = ParentRef {
                session: cx.session.clone(),
                call: cx.call.clone(),
            };
            let request = HelperRequest::new(parent, task, title);
            ToolOutput::Done(match self.kit.helpers.run(request).await {
                Ok(end) => report(&end),
                Err(no) => refusal(&no),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_falls_back_to_the_task_s_first_line() {
        let input = Value::object([("task", Value::from("  Find the port\nin config  "))]);
        let (task, title) = task_of(&input).unwrap();
        assert_eq!(
            (task.as_str(), title.as_str()),
            ("Find the port\nin config", "Find the port")
        );
        let long = "x".repeat(8001);
        let input = Value::object([("task", Value::from(long.as_str()))]);
        assert_eq!(
            task_of(&input),
            Err("task is at most 8,000 characters; this is 8,001.".into())
        );
    }
}
