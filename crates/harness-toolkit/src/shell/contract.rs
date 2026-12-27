// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The exec contract: what every [`ExecBackend`] must do. The scripted
//! backend passes it here; a backend that runs real commands passes the
//! same suite. The suite's commands are plain shell, listed in
//! [`COMMANDS`], so a real backend runs them as they are and the scripted
//! one is told what each does ([`scripted`]).
//!
//! A backend gives the suite a [`Bench`]: a fresh backend per case, and a
//! way to drive its futures.

mod confine;

pub use confine::*;

use super::{Command, Confinement, ExecBackend, ExecResult, Output, Ran, ScriptedExec, Step};
use harness_core::contract::{check_tally, Tally};
use harness_core::future::BoxFuture;
use harness_core::shell::{errors as code, PROCESS_MAX};
use harness_core::{AppId, CallId, SessionId};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// Prints a line and ends.
pub const QUICK: &str = "echo hello";
/// Writes to standard error and fails.
pub const FAILS: &str = "echo oops >&2; exit 3";
/// Writes a line and then stays for ten minutes.
pub const STAYS: &str = "echo one; sleep 600";
/// Writes a line, outlives a one-second wait, writes another and ends.
pub const TALKS: &str = "echo one; sleep 3; echo two";
/// Writes nothing and stays for ten minutes.
pub const SILENT: &str = "sleep 600";
/// The suite's commands.
pub const COMMANDS: &[&str] = &[QUICK, FAILS, STAYS, TALKS, SILENT];

/// How long the suite waits for a command that should end, and for one
/// that should not, in milliseconds.
const LONG: u64 = 60_000;
const SHORT: u64 = 1_000;
/// How often a case reads a process before it gives up on its end.
const READS: usize = 600;

/// What the suite needs beside the backend.
pub trait Bench {
    /// The backend under test.
    type Backend: ExecBackend;

    /// A fresh backend with nothing running, that can apply any
    /// confinement the suite gives.
    fn backend(&self) -> Self::Backend;

    /// Run a future of the backend to its end.
    fn wait<T>(&self, f: BoxFuture<'_, T>) -> T {
        wait(f)
    }

    /// Let a little time pass between two reads of a process.
    fn pause(&self) {
        std::thread::yield_now();
    }

    /// Whether the backend confines: then the rows of [`CONFINE_CASES`]
    /// run too.
    fn confines(&self) -> bool {
        false
    }

    /// Make the backend's confinement program fail.
    fn break_runner(&self, backend: &Self::Backend) {
        let _ = backend;
        panic!("the bench cannot do this");
    }

    /// Put a variable in the backend's own environment.
    fn plant(&self, backend: &Self::Backend, name: &str, value: &str) {
        let _ = (backend, name, value);
        panic!("the bench cannot do this");
    }

    /// Make the next command touch `n` places the confinement forbids.
    fn refuse_many(&self, backend: &Self::Backend, n: usize) {
        let _ = (backend, n);
        panic!("the bench cannot do this");
    }

    /// Whether a file of a folder is as it was before the suite ran.
    fn unchanged(&self, backend: &Self::Backend, folder: &str, path: &str) -> bool {
        let _ = (backend, folder, path);
        true
    }
}

/// Run a future to its end on this thread. Panics with `did not finish`
/// after [`harness_core::contract::WAIT_MAX`]; a backend whose
/// futures need a runtime or wall time to move on gives its own
/// [`Bench::wait`].
pub fn wait<T>(f: BoxFuture<'_, T>) -> T {
    harness_core::contract::wait(f)
}

/// Tell a scripted backend what the suite's commands do.
pub fn scripted(fake: ScriptedExec) -> ScriptedExec {
    fake.on(
        QUICK,
        Step::Exit {
            code: 0,
            output: "hello\n".into(),
        },
    );
    fake.on(
        FAILS,
        Step::Exit {
            code: 3,
            output: "oops\n".into(),
        },
    );
    fake.on(
        STAYS,
        Step::Stay {
            first: "one\n".into(),
            later: Vec::new(),
            exit: None,
        },
    );
    fake.on(
        TALKS,
        Step::Stay {
            first: "one\n".into(),
            later: vec!["two\n".into()],
            exit: Some(0),
        },
    );
    fake.on(
        SILENT,
        Step::Hang {
            output: String::new(),
        },
    );
    fake
}

/// The scripted backend's bench.
pub struct Scripted;

impl Bench for Scripted {
    type Backend = ScriptedExec;

    fn backend(&self) -> ScriptedExec {
        scripted(ScriptedExec::host())
    }
}

/// The scripted backend that confines exactly, with its knobs.
pub struct ScriptedCell;

impl Bench for ScriptedCell {
    type Backend = ScriptedExec;

    fn backend(&self) -> ScriptedExec {
        let fake = scripted(ScriptedExec::cell());
        let refused = "sh: .git/hooks/pre-commit: Operation not permitted\n";
        fake.on(
            PROTECTED,
            Step::Exit {
                code: 1,
                output: refused.into(),
            },
        );
        fake
    }

    fn confines(&self) -> bool {
        true
    }

    fn break_runner(&self, backend: &ScriptedExec) {
        backend.runner_fails(true);
    }

    fn plant(&self, backend: &ScriptedExec, name: &str, value: &str) {
        backend.plant(name, value);
    }

    fn refuse_many(&self, backend: &ScriptedExec, n: usize) {
        backend.refuse_many(n);
    }
}

fn command(session: &str, call: u32, line: &str, wait_ms: u64) -> Command {
    Command {
        session: SessionId::from(session),
        call: CallId::from(format!("cal_{call:04}").as_str()),
        app: AppId::from("chat"),
        folder: "f1".into(),
        dir: String::new(),
        command: line.into(),
        wait_ms,
        confinement: Confinement {
            writable: vec!["f1".into()],
            never: Vec::new(),
            network: false,
        },
    }
}

fn started(ran: ExecResult<Ran>) -> (String, Output) {
    match ran {
        Ok(Ran::Running { process, output }) => (process, output),
        other => panic!("the command must still be running at its deadline: {other:?}"),
    }
}

fn err<T: std::fmt::Debug>(r: ExecResult<T>) -> &'static str {
    r.expect_err("the backend must refuse this").code
}

fn session(s: &str) -> SessionId {
    SessionId::from(s)
}

/// A command that ends within its wait gives its exit code and all it
/// wrote, standard error included, and leaves no process.
pub fn a_command_that_ends_gives_its_code_and_output<B: Bench>(bench: &B) {
    let x = bench.backend();
    let ran = bench.wait(x.run(&command("s1", 1, QUICK, LONG)));
    assert_eq!(
        ran,
        Ok(Ran::Exited {
            code: Some(0),
            output: Output::of("hello\n")
        })
    );
    let ran = bench.wait(x.run(&command("s1", 2, FAILS, LONG)));
    assert_eq!(
        ran,
        Ok(Ran::Exited {
            code: Some(3),
            output: Output::of("oops\n")
        })
    );
    assert!(x.processes(&session("s1")).is_empty());
}

/// A command still running at its deadline becomes a process with what it
/// wrote so far. A read gives only what is new. A stop ends it, and then
/// the id is unknown.
pub fn a_command_past_its_wait_is_a_process_that_is_read_and_stopped<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let (id, first) = started(bench.wait(x.run(&command("s1", 1, STAYS, SHORT))));
    assert_eq!(first, Output::of("one\n"));
    let listed = x.processes(&s1);
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].id.as_str(), listed[0].folder.as_str()),
        (id.as_str(), "f1")
    );
    assert_eq!(listed[0].command, STAYS);
    assert!(listed[0].running);
    // Nothing new: the first line is not given a second time.
    let p = bench.wait(x.read(&s1, &id)).unwrap();
    assert_eq!((p.output, p.ended), (Output::of(""), None));
    let last = bench.wait(x.stop(&s1, &id)).unwrap();
    assert_eq!(last, Output::of(""));
    assert!(x.processes(&s1).is_empty());
    assert_eq!(err(bench.wait(x.read(&s1, &id))), code::UNKNOWN_PROCESS);
    assert_eq!(err(bench.wait(x.stop(&s1, &id))), code::UNKNOWN_PROCESS);
}

/// The reads of a process that ends by itself give the rest of its output
/// once, then its end with the exit code. The read that reports the end
/// is the last.
pub fn reads_cover_the_output_once_and_report_the_end<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let (id, first) = started(bench.wait(x.run(&command("s1", 1, TALKS, SHORT))));
    assert_eq!(first, Output::of("one\n"));
    let mut rest = String::new();
    let mut ended = None;
    for _ in 0..READS {
        let p = bench.wait(x.read(&s1, &id)).unwrap();
        assert_eq!(p.output.omitted, 0);
        rest.push_str(&p.output.text);
        if let Some(e) = p.ended {
            ended = Some(e.code);
            break;
        }
        bench.pause();
    }
    assert_eq!(ended, Some(Some(0)), "the process must end by itself");
    assert_eq!(rest, "two\n");
    assert_eq!(err(bench.wait(x.read(&s1, &id))), code::UNKNOWN_PROCESS);
    assert!(x.processes(&s1).is_empty());
}

/// A session has at most [`PROCESS_MAX`] processes: one more command is
/// refused and does not run. Another session is not counted, and a
/// stopped process makes room.
pub fn one_more_process_than_the_limit_is_refused<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let mut ids = Vec::new();
    for n in 0..PROCESS_MAX {
        let ran = bench.wait(x.run(&command("s1", n as u32 + 1, STAYS, SHORT)));
        ids.push(started(ran).0);
    }
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), PROCESS_MAX, "process ids are unique");
    assert_eq!(
        err(bench.wait(x.run(&command("s1", 9, QUICK, LONG)))),
        code::TOO_MANY
    );
    assert_eq!(x.processes(&s1).len(), PROCESS_MAX);
    // Another session has its own.
    let other = bench.wait(x.run(&command("s2", 1, QUICK, LONG)));
    assert!(matches!(other, Ok(Ran::Exited { code: Some(0), .. })));
    bench.wait(x.stop(&s1, &ids[0])).unwrap();
    let again = bench.wait(x.run(&command("s1", 10, QUICK, LONG)));
    assert!(matches!(again, Ok(Ran::Exited { code: Some(0), .. })));
    bench.wait(x.end(std::slice::from_ref(&s1)));
}

/// A session never reads or stops another session's process.
pub fn a_process_belongs_to_its_session<B: Bench>(bench: &B) {
    let x = bench.backend();
    let (s1, s2) = (session("s1"), session("s2"));
    let (id, _) = started(bench.wait(x.run(&command("s1", 1, STAYS, SHORT))));
    assert!(x.processes(&s2).is_empty());
    assert_eq!(err(bench.wait(x.read(&s2, &id))), code::UNKNOWN_PROCESS);
    assert_eq!(err(bench.wait(x.stop(&s2, &id))), code::UNKNOWN_PROCESS);
    assert_eq!(x.processes(&s1).len(), 1);
    bench.wait(x.stop(&s1, &id)).unwrap();
}

/// A stop request ends the command its call is waiting on: the run ends
/// as stopped, long before its wait, and nothing is left running. A stop
/// request for another call, or with nothing waiting, changes nothing.
pub fn a_stop_request_ends_the_waiting_command<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let waiting = command("s1", 1, SILENT, LONG * 10);
    x.cancel(&s1, &waiting.call);
    let done = AtomicBool::new(false);
    let ran = std::thread::scope(|scope| {
        scope.spawn(|| {
            // Ask until the run has ended: a request that comes before
            // the command is waiting is left alone.
            while !done.load(SeqCst) {
                x.cancel(&s1, &CallId::from("cal_0099"));
                x.cancel(&session("s2"), &waiting.call);
                x.cancel(&s1, &waiting.call);
                std::thread::yield_now();
            }
        });
        let ran = bench.wait(x.run(&waiting));
        done.store(true, SeqCst);
        ran
    });
    assert!(matches!(ran, Ok(Ran::Stopped { .. })), "{ran:?}");
    assert!(x.processes(&s1).is_empty());
    // The backend still runs commands for that session.
    let ran = bench.wait(x.run(&command("s1", 2, QUICK, LONG)));
    assert!(matches!(ran, Ok(Ran::Exited { code: Some(0), .. })));
}

/// Ending sessions ends their processes and leaves the others'.
pub fn ending_sessions_ends_their_processes<B: Bench>(bench: &B) {
    let x = bench.backend();
    let (s1, s2, s3) = (session("s1"), session("s2"), session("s3"));
    let (a, _) = started(bench.wait(x.run(&command("s1", 1, STAYS, SHORT))));
    started(bench.wait(x.run(&command("s2", 1, STAYS, SHORT))));
    let (c, _) = started(bench.wait(x.run(&command("s3", 1, STAYS, SHORT))));
    bench.wait(x.end(&[s1.clone(), s2.clone()]));
    assert!(x.processes(&s1).is_empty());
    assert!(x.processes(&s2).is_empty());
    assert_eq!(err(bench.wait(x.read(&s1, &a))), code::UNKNOWN_PROCESS);
    assert_eq!(x.processes(&s3).len(), 1);
    bench.wait(x.stop(&s3, &c)).unwrap();
    // Ending a session with nothing running is fine.
    bench.wait(x.end(&[s1]));
}

/// The number of cases [`tally`] runs.
pub const CASES: usize = 7;

/// Every case over `bench`, counted, each named after its function.
/// Panics on the first failure, with the case's name first.
pub fn tally<B: Bench>(bench: &B) -> Tally {
    let mut t = Tally::new();
    t.case("a_command_that_ends_gives_its_code_and_output", || {
        a_command_that_ends_gives_its_code_and_output(bench)
    });
    t.case(
        "a_command_past_its_wait_is_a_process_that_is_read_and_stopped",
        || a_command_past_its_wait_is_a_process_that_is_read_and_stopped(bench),
    );
    t.case("reads_cover_the_output_once_and_report_the_end", || {
        reads_cover_the_output_once_and_report_the_end(bench)
    });
    t.case("one_more_process_than_the_limit_is_refused", || {
        one_more_process_than_the_limit_is_refused(bench)
    });
    t.case("a_process_belongs_to_its_session", || {
        a_process_belongs_to_its_session(bench)
    });
    t.case("a_stop_request_ends_the_waiting_command", || {
        a_stop_request_ends_the_waiting_command(bench)
    });
    t.case("ending_sessions_ends_their_processes", || {
        ending_sessions_ends_their_processes(bench)
    });
    if bench.confines() {
        confine::rows(bench, &mut t);
    }
    t
}

/// Every case, in order; panics on the first failure, with the case's
/// name first, and when a case did not run.
pub fn run<B: Bench>(bench: &B) {
    let t = tally(bench);
    let cases = CASES
        + if bench.confines() {
            CONFINE_CASES.len()
        } else {
            0
        };
    check_tally(&t, cases, &[]).unwrap_or_else(|e| panic!("shell contract: {e}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-PRM-17-2, T-PRM-19-3, T-PRM-20-2
    #[test]
    fn the_scripted_backend_passes_the_contract() {
        run(&Scripted);
        run(&ScriptedCell);
        assert_eq!(tally(&ScriptedCell).ran, CASES + 6);
    }

    /// A cell that says it confines only in part breaks the contract.
    #[test]
    #[should_panic(expected = "confined_equals_full_enforcement")]
    fn a_cell_that_enforces_in_part_fails_the_contract() {
        struct Partly;
        impl Bench for Partly {
            type Backend = ScriptedExec;
            fn backend(&self) -> ScriptedExec {
                let fake = ScriptedCell.backend();
                fake.enforce(super::super::Enforcement::Partial);
                fake
            }
            fn confines(&self) -> bool {
                true
            }
            fn break_runner(&self, b: &ScriptedExec) {
                b.runner_fails(true);
            }
            fn plant(&self, b: &ScriptedExec, name: &str, value: &str) {
                b.plant(name, value);
            }
            fn refuse_many(&self, b: &ScriptedExec, n: usize) {
                b.refuse_many(n);
            }
        }
        tally(&Partly);
    }

    /// A bench that cannot break its runner fails the first row.
    #[test]
    #[should_panic(expected = "runner_failure_runs_nothing: the bench cannot do this")]
    fn a_bench_without_its_hooks_fails_the_rows() {
        struct Bare;
        impl Bench for Bare {
            type Backend = ScriptedExec;
            fn backend(&self) -> ScriptedExec {
                ScriptedCell.backend()
            }
            fn confines(&self) -> bool {
                true
            }
        }
        tally(&Bare);
    }

    /// The suite bites: a backend that forgets the limit fails it.
    #[test]
    #[should_panic(
        expected = "one_more_process_than_the_limit_is_refused: the backend must refuse this"
    )]
    fn a_backend_without_the_limit_fails_the_contract() {
        struct NoLimit;
        impl Bench for NoLimit {
            type Backend = ScriptedExec;
            fn backend(&self) -> ScriptedExec {
                // Every command does what the suite expects, but any
                // number of processes may run.
                let fake = scripted(ScriptedExec::host());
                fake.limit(usize::MAX);
                fake
            }
        }
        tally(&NoLimit);
    }
}
