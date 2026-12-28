// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `todo` and `plan`: per-session lists. Their state is a pure function of
//! the session's own calls (`harness_core::lists`), so after a restart or
//! a fork [`Todo::replay`] and [`PlanTool::replay`] rebuild it from the
//! log. A helper's list is its own: nothing is copied to or from its
//! parent.

use harness_core::future::{ready, BoxFuture};
use harness_core::lists::{self, PlanState, TodoItem};
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::BTreeMap;
use std::sync::Mutex;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `todo`: add, start, check off, remove or list items for the session.
#[derive(Debug, Default)]
pub struct Todo {
    lists: Mutex<BTreeMap<SessionId, Vec<TodoItem>>>,
}

impl Todo {
    /// Rebuild a session's list from its log.
    pub fn replay(&self, session: &SessionId, events: &[SessionEvent]) {
        lock(&self.lists).insert(session.clone(), lists::todo_state(events));
    }

    /// A session's list as the model sees it.
    pub fn render(&self, session: &SessionId) -> String {
        let lists = lock(&self.lists);
        lists::render_todo(lists.get(session).map_or(&[][..], |v| &v[..]))
    }
}

impl Tool for Todo {
    fn spec(&self) -> ToolSpec {
        lists::todo_spec()
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        let mut lists = lock(&self.lists);
        let items = lists.entry(cx.session.clone()).or_default();
        let mut next = items.clone();
        ready(ToolOutput::Done(
            match lists::todo_apply(&mut next, input) {
                Ok(text) => {
                    *items = next;
                    ToolDone::ok(text)
                }
                Err(msg) => ToolDone::error("tool.input", &msg),
            },
        ))
    }
}

/// `plan`: record or replace the plan for a multi-step task.
#[derive(Debug, Default)]
pub struct PlanTool {
    plans: Mutex<BTreeMap<SessionId, PlanState>>,
}

impl PlanTool {
    /// Rebuild a session's plan from its log.
    pub fn replay(&self, session: &SessionId, events: &[SessionEvent]) {
        let mut plans = lock(&self.plans);
        match lists::plan_state(events) {
            Some(p) => plans.insert(session.clone(), p),
            None => plans.remove(session),
        };
    }

    /// A session's plan as the model sees it.
    pub fn render(&self, session: &SessionId) -> Option<String> {
        lock(&self.plans).get(session).map(lists::render_plan)
    }
}

impl Tool for PlanTool {
    fn spec(&self) -> ToolSpec {
        lists::plan_spec()
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        let out = match lists::plan_parse(input) {
            Ok(plan) => {
                let n = plan.steps.len();
                lock(&self.plans).insert(cx.session.clone(), plan);
                ToolDone::ok(format!("Plan recorded: {n} steps."))
            }
            Err(msg) => ToolDone::error("tool.input", &msg),
        };
        ready(ToolOutput::Done(out))
    }
}
