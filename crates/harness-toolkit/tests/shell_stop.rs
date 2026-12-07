// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A stop request at any moment of a shell call: exactly one result, a
//! request to the backend, and no command left running.

mod shell_common;

use harness_core::shell::PROCESS_MAX;
use harness_core::*;
use harness_toolkit::shell::{ExecBackend, Step};
use harness_tools::{Tool, ToolOutput};
use shell_common::*;
use std::task::{Context, Poll, Waker};

fn hangs(k: &Kit) {
    k.exec.on(
        "sleep 600",
        Step::Hang {
            output: String::new(),
        },
    );
}

#[test]
fn a_stop_during_a_command_gives_one_cancelled_result_and_reaches_the_backend() {
    let k = kit();
    hangs(&k);
    let (input, c) = (run_in("sleep 600"), cx("s1", 1));
    k.access("run_command", &input, &c).unwrap();
    let tool = k.tool("run_command");
    let mut run = tool.call(&input, &c);
    let mut task = Context::from_waker(Waker::noop());
    assert!(run.as_mut().poll(&mut task).is_pending());
    assert_eq!(k.exec.alive(), 1);
    // A stop for another call, or another session, changes nothing.
    tool.cancel(&c.session, &CallId::from("cal_0099"));
    tool.cancel(&SessionId::from("s2"), &c.call);
    assert!(run.as_mut().poll(&mut task).is_pending());
    assert!(k.exec.cancels().is_empty());

    tool.cancel(&c.session, &c.call);
    let Poll::Ready(ToolOutput::Done(done)) = run.as_mut().poll(&mut task) else {
        panic!("the stop ends the call");
    };
    drop(run);
    assert_eq!(done.outcome, ToolOutcome::Cancelled);
    assert_eq!(k.exec.cancels(), [(c.session.clone(), c.call.clone())]);
    assert_eq!(k.exec.alive(), 0, "no child is left running");
    // The call is over: it cannot run a second time.
    assert_eq!(
        code(&k.call("run_command", &input, &c)),
        Some("tool.unresolved")
    );
}

#[test]
fn a_stop_before_the_command_starts_keeps_it_from_starting() {
    let k = kit();
    hangs(&k);
    let (input, c) = (run_in("sleep 600"), cx("s1", 1));
    k.access("run_command", &input, &c).unwrap();
    k.tool("run_command").cancel(&c.session, &c.call);
    let done = k.call("run_command", &input, &c);
    assert_eq!(done.outcome, ToolOutcome::Cancelled);
    assert!(k.exec.ran().is_empty());
    assert_eq!(k.exec.alive(), 0);
}

#[test]
fn a_run_that_is_given_up_stops_its_command() {
    let k = kit();
    hangs(&k);
    let (input, c) = (run_in("sleep 600"), cx("s1", 1));
    k.access("run_command", &input, &c).unwrap();
    let mut run = k.tool("run_command").call(&input, &c);
    let mut task = Context::from_waker(Waker::noop());
    assert!(run.as_mut().poll(&mut task).is_pending());
    drop(run);
    assert_eq!(k.exec.cancels(), [(c.session.clone(), c.call.clone())]);
    assert_eq!(k.exec.alive(), 0);
}

fn late(k: &Kit) {
    k.exec.on(
        "npm start",
        Step::Late {
            first: "ready\n".into(),
        },
    );
}

/// The command reached its deadline and is a process, but its run has not
/// given the id yet when the stop comes. The backend leaves a process
/// alone on a stop request, so the call ends it by id.
#[test]
fn a_stop_after_the_deadline_ends_the_process_the_command_became() {
    let k = kit();
    late(&k);
    let (input, c) = (run_in("npm start"), cx("s1", 1));
    k.access("run_command", &input, &c).unwrap();
    let tool = k.tool("run_command");
    let mut run = tool.call(&input, &c);
    let mut task = Context::from_waker(Waker::noop());
    assert!(run.as_mut().poll(&mut task).is_pending());
    assert!(k.exec.deadline(&c.session, &c.call));
    assert_eq!(ExecBackend::processes(&*k.exec, &c.session).len(), 1);

    tool.cancel(&c.session, &c.call);
    assert_eq!(k.exec.alive(), 1, "the request alone leaves a process");
    let Poll::Ready(ToolOutput::Done(done)) = run.as_mut().poll(&mut task) else {
        panic!("the stop ends the call");
    };
    drop(run);
    assert_eq!(done.outcome, ToolOutcome::Cancelled);
    assert!(meta(&done, "process").is_none());
    assert_eq!(k.exec.stops(), [(c.session.clone(), "p1".to_owned())]);
    assert_eq!(k.exec.alive(), 0, "no process is left without an id");
    assert!(ExecBackend::processes(&*k.exec, &c.session).is_empty());
}

/// Without a stop the same command gives its process id as any other.
#[test]
fn a_command_that_becomes_a_process_late_gives_its_id() {
    let k = kit();
    late(&k);
    let (input, c) = (run_in("npm start"), cx("s1", 1));
    k.access("run_command", &input, &c).unwrap();
    let mut run = k.tool("run_command").call(&input, &c);
    let mut task = Context::from_waker(Waker::noop());
    assert!(run.as_mut().poll(&mut task).is_pending());
    assert!(k.exec.deadline(&c.session, &c.call));
    let Poll::Ready(ToolOutput::Done(done)) = run.as_mut().poll(&mut task) else {
        panic!("the deadline ends the wait");
    };
    drop(run);
    assert_eq!(done.outcome, ToolOutcome::Ok);
    assert_eq!(meta(&done, "process"), Some(&Value::from("p1")));
    assert!(k.exec.stops().is_empty());
    assert_eq!(k.exec.alive(), 1);
    // A stop that comes after the result changes nothing.
    k.tool("run_command").cancel(&c.session, &c.call);
    assert_eq!(k.exec.alive(), 1);
}

/// A stop before the deadline ends the command: it never becomes a
/// process.
#[test]
fn a_stop_before_the_deadline_keeps_the_command_from_becoming_a_process() {
    let k = kit();
    late(&k);
    let (input, c) = (run_in("npm start"), cx("s1", 1));
    k.access("run_command", &input, &c).unwrap();
    let tool = k.tool("run_command");
    let mut run = tool.call(&input, &c);
    let mut task = Context::from_waker(Waker::noop());
    assert!(run.as_mut().poll(&mut task).is_pending());
    tool.cancel(&c.session, &c.call);
    assert!(!k.exec.deadline(&c.session, &c.call));
    let Poll::Ready(ToolOutput::Done(done)) = run.as_mut().poll(&mut task) else {
        panic!("the stop ends the call");
    };
    drop(run);
    assert_eq!(done.outcome, ToolOutcome::Cancelled);
    assert!(k.exec.stops().is_empty());
    assert_eq!(k.exec.alive(), 0);
}

/// A small generator, so the walk below is the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % below
    }
}

/// Over generated sequences of commands, reads, stops and stop requests
/// at every moment of a call: each call ends with exactly one result, a
/// stopped call's command is not left running, and a session never has
/// more than its four processes.
#[test]
fn a_stop_at_any_moment_leaves_one_result_and_no_running_child() {
    for seed in 1..=300u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let k = kit();
        hangs(&k);
        late(&k);
        k.exec.on("make serve", stays());
        k.exec.on(
            "ls",
            Step::Exit {
                code: 0,
                output: "a\n".into(),
            },
        );
        let tool = k.tool("run_command");
        let mut task = Context::from_waker(Waker::noop());
        for n in 0..40u32 {
            let lines = ["sleep 600", "make serve", "ls", "npm start"];
            let line = lines[rng.next(4) as usize];
            let (input, c) = (run_in(line), cx("s1", n));
            // When the stop comes: before the call resolves, before it
            // runs, while it runs, after it ended, or never.
            let stop_at = rng.next(5);
            let stop = || tool.cancel(&c.session, &c.call);
            if stop_at == 0 {
                stop();
            }
            let resolved = k.access("run_command", &input, &c).is_ok();
            assert!(resolved);
            if stop_at == 1 {
                stop();
            }
            let mut results = 0;
            let mut cancelled = false;
            let mut run = tool.call(&input, &c);
            let mut polled = run.as_mut().poll(&mut task);
            if polled.is_pending() {
                let waits = line == "sleep 600" || line == "npm start";
                assert!(waits, "only a waiting command is pending");
                // Nothing ends it but a stop, or its deadline.
                assert!(run.as_mut().poll(&mut task).is_pending());
                // Now and then the deadline passes just before the stop.
                if rng.next(2) == 0 {
                    let became = k.exec.deadline(&c.session, &c.call);
                    assert_eq!(became, line == "npm start");
                }
                stop();
                polled = run.as_mut().poll(&mut task);
            }
            if let Poll::Ready(ToolOutput::Done(done)) = polled {
                results += 1;
                cancelled = done.outcome == ToolOutcome::Cancelled;
                if stop_at == 1 {
                    assert!(cancelled, "a call stopped before it ran does not run");
                }
            }
            drop(run);
            if stop_at == 3 {
                stop();
            }
            assert_eq!(results, 1, "seed {seed} call {n}");
            // A second run of the same call gives nothing more.
            assert_eq!(
                code(&k.call("run_command", &input, &c)),
                Some("tool.unresolved")
            );
            // Whatever is alive is a process the session can see: nothing
            // is left waiting in the foreground, stopped or not.
            let listed = ExecBackend::processes(&*k.exec, &c.session);
            assert_eq!(k.exec.alive(), listed.len(), "seed {seed} call {n}");
            assert!(listed.len() <= PROCESS_MAX);
            // Every such command was stopped: none is left as a process.
            assert!(listed.iter().all(|p| p.command != "npm start"));
            if cancelled {
                assert!(k.exec.ran().iter().filter(|r| r.call == c.call).count() <= 1);
            }
            // Now and then a process is read or stopped.
            let p = args([("process", ["p1", "p2", "p3", "p9"][rng.next(4) as usize])]);
            let name = ["process_read", "process_stop"][rng.next(2) as usize];
            let done = k.go(name, &p, &cx("s1", 1000 + n));
            assert!(
                done.outcome == ToolOutcome::Ok || code(&done) == Some("shell.unknown_process")
            );
        }
    }
}
