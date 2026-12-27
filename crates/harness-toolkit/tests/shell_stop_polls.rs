// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A stop before any poll of a run that takes five: one result, and no
//! child left behind, whatever the backend answers.

mod shell_common;

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::shell::contract::wait;
use harness_toolkit::shell::*;
use harness_toolkit::MemoryGrants;
use harness_tools::{Tool, ToolOutput};
use shell_common::*;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// The scripted backend, with runs that take five polls. A stop request
/// before the fifth gives `Stopped` when `honours`; otherwise the run
/// answers what its command does, as a backend whose result came first.
struct Polls {
    inner: ScriptedExec,
    honours: bool,
    cancelled: Mutex<Vec<(SessionId, CallId)>>,
}

const POLLS: u32 = 5;

impl ExecBackend for Polls {
    fn name(&self) -> &'static str {
        "host"
    }
    fn confined(&self) -> bool {
        false
    }
    fn run<'a>(&'a self, command: &'a Command) -> BoxFuture<'a, ExecResult<Ran>> {
        let mut polls = 0;
        let mut inner: Option<BoxFuture<'a, ExecResult<Ran>>> = None;
        Box::pin(std::future::poll_fn(move |cx| {
            let key = (command.session.clone(), command.call.clone());
            let stopped = self.cancelled.lock().unwrap().contains(&key);
            if stopped && self.honours && inner.is_none() {
                return Poll::Ready(Ok(Ran::Stopped {
                    output: Output::default(),
                }));
            }
            polls += 1;
            if polls < POLLS && inner.is_none() {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            inner
                .get_or_insert_with(|| self.inner.run(command))
                .as_mut()
                .poll(cx)
        }))
    }
    fn read<'a>(&'a self, s: &'a SessionId, p: &'a str) -> BoxFuture<'a, ExecResult<Progress>> {
        self.inner.read(s, p)
    }
    fn stop<'a>(&'a self, s: &'a SessionId, p: &'a str) -> BoxFuture<'a, ExecResult<Output>> {
        self.inner.stop(s, p)
    }
    fn cancel(&self, session: &SessionId, call: &CallId) {
        let key = (session.clone(), call.clone());
        self.cancelled.lock().unwrap().push(key);
        self.inner.cancel(session, call);
    }
    fn processes(&self, session: &SessionId) -> Vec<Process> {
        self.inner.processes(session)
    }
    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.inner.end(sessions)
    }
}

fn tools(backend: Arc<Polls>) -> Vec<Arc<ShellTool>> {
    let design = folder("f1", "Design");
    let grants = Arc::new(MemoryGrants::new(vec![
        grant(Effect::ReadsPrivateData, design.clone()),
        grant(Effect::ExecutesCode, design),
    ]));
    ShellKit::new(backend, grants).shell_tools()
}

// T-SHL-12-1
#[test]
fn a_stop_at_any_moment_leaves_one_result_and_no_child() {
    let lines = ["ls", "make serve", "sleep 600"];
    for honours in [true, false] {
        for line in lines {
            for k in 0..=6u32 {
                let inner = ScriptedExec::host();
                inner.on(
                    "ls",
                    Step::Exit {
                        code: 0,
                        output: "a\n".into(),
                    },
                );
                inner.on("make serve", stays());
                inner.on(
                    "sleep 600",
                    Step::Hang {
                        output: String::new(),
                    },
                );
                let backend = Arc::new(Polls {
                    inner,
                    honours,
                    cancelled: Mutex::new(Vec::new()),
                });
                let all = tools(backend.clone());
                let tool = all.iter().find(|t| t.spec().name == "run_command").unwrap();
                let (input, c) = (run_in(line), cx("s1", 1));
                assert!(wait(tool.access(&input, &c).unwrap()).is_ok());
                let mut task = Context::from_waker(Waker::noop());
                let mut call = tool.call(&input, &c);
                let mut results = Vec::new();
                for poll in 0..40u32 {
                    if poll == k {
                        tool.cancel(&c.session, &c.call);
                    }
                    if let Poll::Ready(ToolOutput::Done(done)) = call.as_mut().poll(&mut task) {
                        results.push(done);
                        break;
                    }
                }
                drop(call);
                let at = format!("{line}, stop before poll {k}, honours {honours}");
                assert_eq!(results.len(), 1, "{at}");
                let done = &results[0];
                let stopped_first = k < POLLS;
                if stopped_first && honours {
                    assert_eq!(done.outcome, ToolOutcome::Cancelled, "{at}");
                }
                if line == "sleep 600" {
                    assert_eq!(done.outcome, ToolOutcome::Cancelled, "{at}");
                }
                let listed = backend.processes(&c.session);
                if done.outcome == ToolOutcome::Cancelled {
                    assert!(listed.is_empty(), "{at}: {listed:?}");
                } else {
                    let process = meta(done, "process").and_then(Value::as_str);
                    let ids: Vec<&str> = listed.iter().map(|p| p.id.as_str()).collect();
                    assert_eq!(ids, process.into_iter().collect::<Vec<_>>(), "{at}");
                }
                assert_eq!(backend.inner.alive(), listed.len(), "{at}");
            }
        }
    }
}

// T-SHL-12-3
#[test]
fn cancelling_a_waiting_read_keeps_the_process() {
    let k = kit();
    k.exec.on(
        "make watch",
        Step::Timed {
            first: String::new(),
            later: Vec::new(),
            exit: None,
        },
    );
    let started = Value::object([
        ("path", Value::from("Design")),
        ("command", Value::from("make watch")),
        ("wait_seconds", Value::from(0u64)),
    ]);
    let done = k.go("run_command", &started, &cx("s1", 1));
    assert_eq!(
        meta(&done, "process"),
        Some(&Value::from("p1")),
        "{}",
        text(&done)
    );
    k.exec.hold_clock(true);
    let input = Value::object([
        ("process", Value::from("p1")),
        ("wait_seconds", Value::from(60u64)),
    ]);
    let (tool, c) = (k.tool("process_read"), cx("s1", 2));
    assert!(k.access("process_read", &input, &c).is_ok());
    let mut task = Context::from_waker(Waker::noop());
    let mut call = tool.call(&input, &c);
    assert!(call.as_mut().poll(&mut task).is_pending(), "the read waits");
    tool.cancel(&c.session, &c.call);
    let Poll::Ready(ToolOutput::Done(done)) = call.as_mut().poll(&mut task) else {
        panic!("a cancelled read ends at once");
    };
    assert_eq!(done.outcome, ToolOutcome::Cancelled);
    drop(call);
    let listed = k.exec.processes(&c.session);
    assert_eq!(listed.len(), 1);
    assert!(listed[0].id == "p1" && listed[0].running);
    assert!(
        k.exec.stops().is_empty(),
        "the backend's stop was not called"
    );
}
