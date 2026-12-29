// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The kits-shell fixture's results are what the shell tools return.
//! Every recorded call is resolved and run again over the fixture's
//! script, in order: its content, meta and error code must match the
//! recorded result, and an approval request must show the scope, preview,
//! reversibility and remember the tool's access gave. A denied call is
//! resolved and never run; a cancelled one is stopped while it runs.

mod shell_common;

use harness_core::access::Access;
use harness_core::*;
use harness_testkit::fixtures::{kits_shell, kits_shell::Does};
use harness_toolkit::shell::{ScriptedExec, Step};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use shell_common::*;
use std::collections::HashMap;
use std::task::{Context, Poll, Waker};

fn scripted() -> ScriptedExec {
    let exec = ScriptedExec::host();
    for (command, does) in kits_shell::SCRIPT {
        let step = match *does {
            Does::Exit(code, output) => Step::Exit {
                code,
                output: output.into(),
            },
            Does::Stay(first, later) => Step::Stay {
                first: first.into(),
                later: later.iter().map(|l| (*l).to_owned()).collect(),
                exit: None,
            },
            Does::Hang => Step::Hang {
                output: String::new(),
            },
        };
        exec.on(command, step);
    }
    exec
}

#[test]
fn the_fixture_is_what_the_tools_return() {
    let k = kit_over(scripted());
    let mut open: HashMap<CallId, (ToolCall, ToolCtx, Result<Access, ToolDone>)> = HashMap::new();
    let (mut checked, mut asked, mut cancelled) = (0, 0, 0);
    for e in kits_shell().events {
        match e.event {
            Event::ToolCall(c) => {
                let cx = ToolCtx {
                    session: e.session.clone(),
                    app: AppId::from("chat"),
                    call: c.call.clone(),
                    now: 0,
                    child: None,
                    result_cap: Some(kits_shell::CAP),
                    turn: None,
                    asker: None,
                    approved: false,
                };
                let access = k.access(&c.tool, &c.input, &cx);
                open.insert(c.call.clone(), (c, cx, access));
            }
            Event::ApprovalRequest(a) => {
                let (c, _, access) = &open[a.call.as_ref().unwrap()];
                let access = access.as_ref().expect("only a resolved call asks");
                assert_eq!(a.scope.as_ref(), Some(&access.scope));
                assert_eq!(a.preview, access.preview);
                assert_eq!(a.reversible, Some(access.reversible));
                assert_eq!(a.remember, Some(access.remember.clone()));
                assert_eq!(a.remember, Some(Remember::Once));
                // The whole command is on the request.
                let command = c.input.get("command").and_then(Value::as_str);
                assert_eq!(Some(a.preview[0].value.as_str()), command);
                assert_eq!(a.effects, c.effects);
                asked += 1;
            }
            Event::ToolResult(r) => {
                let (c, cx, access) = open.remove(&r.call).expect("a result follows its call");
                let tool = k.tool(&c.tool);
                let done = match (&r.outcome, access) {
                    (ToolOutcome::Denied, access) => {
                        assert!(access.is_ok());
                        continue;
                    }
                    (_, Err(d)) => d,
                    (ToolOutcome::Cancelled, Ok(_)) => {
                        // The person stops it while it runs.
                        let mut run = tool.call(&c.input, &cx);
                        let mut task = Context::from_waker(Waker::noop());
                        assert!(run.as_mut().poll(&mut task).is_pending());
                        tool.cancel(&cx.session, &cx.call);
                        let Poll::Ready(ToolOutput::Done(d)) = run.as_mut().poll(&mut task) else {
                            panic!("the stop ends the call");
                        };
                        assert_eq!(d.outcome, ToolOutcome::Cancelled);
                        assert_eq!(d.content, r.content);
                        cancelled += 1;
                        continue;
                    }
                    (_, Ok(_)) => k.call(&c.tool, &c.input, &cx),
                };
                assert_eq!(done.outcome, r.outcome, "{}", r.call.as_str());
                assert_eq!(done.content, r.content, "{}", r.call.as_str());
                assert_eq!(done.meta, r.meta, "{}", r.call.as_str());
                assert_eq!(
                    done.error.map(|e| e.code),
                    r.error.map(|e| e.code),
                    "{}",
                    r.call.as_str()
                );
                checked += 1;
            }
            _ => {}
        }
    }
    assert!(open.is_empty(), "every call has its result");
    assert_eq!((checked, asked, cancelled), (5, 4, 1));
    // The denied command never ran, the stopped one is not left running,
    // and the process was stopped.
    let ran: Vec<String> = k.exec.ran().into_iter().map(|c| c.command).collect();
    assert_eq!(ran, ["make test", "make serve", "make deploy"]);
    assert_eq!(k.exec.alive(), 0);
    assert_eq!(k.exec.cancels().len(), 1);
}

/// Every command of the session asked, under the code rule first and the
/// three-flag rule once a command had run; and each call has one result.
#[test]
fn the_fixture_asks_for_every_command_and_has_one_result_per_call() {
    let events = kits_shell().events;
    let mut rules = Vec::new();
    let mut calls: Vec<(CallId, String)> = Vec::new();
    for e in &events {
        match &e.event {
            Event::ToolCall(c) => calls.push((c.call.clone(), c.tool.clone())),
            Event::ApprovalRequest(a) => rules.push(a.rule.clone()),
            _ => {}
        }
    }
    assert_eq!(
        rules,
        [
            ApprovalRule::ExecutesCode,
            ApprovalRule::ThreeFlag,
            ApprovalRule::ThreeFlag,
            ApprovalRule::ThreeFlag
        ]
    );
    assert_eq!(
        calls.iter().filter(|c| c.1 == "run_command").count(),
        rules.len()
    );
    for (call, _) in calls {
        let results = events
            .iter()
            .filter(|e| matches!(&e.event, Event::ToolResult(r) if r.call == call))
            .count();
        assert_eq!(results, 1, "{}", call.as_str());
    }
}
