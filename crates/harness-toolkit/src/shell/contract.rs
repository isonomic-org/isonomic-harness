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

mod benches;
mod confine;
mod input;
mod process;

pub use benches::*;
pub use confine::*;
pub use input::*;
pub use process::*;

use super::{Command, Confinement, ExecBackend, ExecResult, Output, Ran, Stdin};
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
pub const COMMANDS: &[&str] = &[
    QUICK, FAILS, STAYS, TALKS, SILENT, SLOW, BIG, ENV, READS, PROMPT, SLEEPS,
];

/// How long the suite waits for a command that should end, and for one
/// that should not, in milliseconds.
const LONG: u64 = 60_000;
const SHORT: u64 = 1_000;
/// How often a case reads a process before it gives up on its end.
const READS_MAX: usize = 600;

/// What a bench can do. A case that needs more is skipped and counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BenchCaps {
    /// Commands are real: signals, process groups, a file system.
    pub real: bool,
    /// The backend confines: files outside the folders are refused.
    pub confines: bool,
    /// It can give a pseudo-terminal.
    pub terminal: bool,
    /// The bench can move the backend's clock.
    pub clock: bool,
}

impl BenchCaps {
    /// Needs nothing.
    pub const NONE: BenchCaps = BenchCaps {
        real: false,
        confines: false,
        terminal: false,
        clock: false,
    };

    /// Whether a bench with these capabilities can run a case that needs
    /// `needs`.
    pub fn covers(self, needs: BenchCaps) -> bool {
        (self.real || !needs.real)
            && (self.confines || !needs.confines)
            && (self.terminal || !needs.terminal)
            && (self.clock || !needs.clock)
    }

    /// Whether it has the capability of this name.
    fn has(self, name: &str) -> bool {
        match name {
            "real" => self.real,
            "confines" => self.confines,
            "terminal" => self.terminal,
            _ => self.clock,
        }
    }

    /// The first capability of `needs` these lack, by name.
    fn lacks(self, needs: BenchCaps) -> &'static str {
        let all = [
            (needs.real && !self.real, "real"),
            (needs.confines && !self.confines, "confines"),
            (needs.terminal && !self.terminal, "terminal"),
            (needs.clock && !self.clock, "clock"),
        ];
        all.iter().find(|(l, _)| *l).map_or("", |(_, n)| n)
    }
}

/// What the suite needs beside the backend.
pub trait Bench {
    /// The backend under test.
    type Backend: ExecBackend;

    /// A fresh backend with nothing running, that can apply any
    /// confinement the suite gives.
    fn backend(&self) -> Self::Backend;

    /// What the bench can do. By default nothing more than every bench,
    /// and confinement when [`confines`](Self::confines) says so.
    fn caps(&self) -> BenchCaps {
        BenchCaps {
            confines: self.confines(),
            ..BenchCaps::NONE
        }
    }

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

    /// Move the backend's clock (a bench with `clock`).
    fn advance(&self, backend: &Self::Backend, ms: u64) {
        let _ = (backend, ms);
        panic!("the bench cannot do this");
    }

    /// The live members of the process trees the backend started for a
    /// session (a bench with `real`).
    fn alive(&self, backend: &Self::Backend, session: &SessionId) -> usize {
        let _ = (backend, session);
        panic!("the bench cannot do this");
    }

    /// A folder outside every linked one, as a path a command can name.
    fn outside(&self) -> String {
        "/outside".into()
    }

    /// Put a start file in the home folder that prints [`STARTED`] when
    /// a shell reads it (a bench with `real`).
    fn home_with_start_file(&self, backend: &Self::Backend) {
        let _ = backend;
        panic!("the bench cannot do this");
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

pub(super) fn command(session: &str, call: u32, line: &str, wait_ms: u64) -> Command {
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
            read_only: Vec::new(),
            never: Vec::new(),
            network: false,
        },
        env: Vec::new(),
        input: Stdin::Closed,
    }
}

/// The command with a terminal for its input.
pub(super) fn with_input(mut c: Command) -> Command {
    c.input = Stdin::Terminal;
    c
}

pub(super) fn started(ran: ExecResult<Ran>) -> (String, Output) {
    match ran {
        Ok(Ran::Running {
            process, output, ..
        }) => (process, output),
        other => panic!("the command must still be running at its deadline: {other:?}"),
    }
}

pub(super) fn err<T: std::fmt::Debug>(r: ExecResult<T>) -> &'static str {
    r.expect_err("the backend must refuse this").code
}

pub(super) fn session(s: &str) -> SessionId {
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
    let ran = bench.wait(x.run(&command("s1", 1, STAYS, SHORT)));
    // Without input it has no terminal and waits for nothing.
    let flags = match &ran {
        Ok(Ran::Running {
            terminal, waiting, ..
        }) => (*terminal, *waiting),
        _ => (true, true),
    };
    assert_eq!(flags, (false, false), "{ran:?}");
    let (id, first) = started(ran);
    assert_eq!(first, Output::of("one\n"));
    let listed = x.processes(&s1);
    assert_eq!(listed.len(), 1);
    let p = &listed[0];
    assert_eq!(
        (p.takes_input, p.terminal, p.waiting),
        (false, false, false)
    );
    assert!(p.bytes >= 4, "it wrote one line: {}", p.bytes);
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
    for _ in 0..READS_MAX {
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

/// One case: its name and what it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counted {
    /// The case's function name.
    pub name: &'static str,
    /// What a bench needs to run it.
    pub needs: BenchCaps,
}

const fn needs(real: bool, confines: bool, terminal: bool, clock: bool) -> BenchCaps {
    BenchCaps {
        real,
        confines,
        terminal,
        clock,
    }
}

const ANY: BenchCaps = BenchCaps::NONE;
const R: BenchCaps = needs(true, false, false, false);
const C: BenchCaps = needs(false, true, false, false);
const T: BenchCaps = needs(false, false, true, false);
const K: BenchCaps = needs(false, false, false, true);

const fn case(name: &'static str, needs: BenchCaps) -> Counted {
    Counted { name, needs }
}

/// Every case, in the order they run.
pub const CASES: &[Counted] = &[
    case("a_command_that_ends_gives_its_code_and_output", ANY),
    case(
        "a_command_past_its_wait_is_a_process_that_is_read_and_stopped",
        ANY,
    ),
    case("reads_cover_the_output_once_and_report_the_end", ANY),
    case("one_more_process_than_the_limit_is_refused", ANY),
    case("a_process_belongs_to_its_session", ANY),
    case("a_stop_request_ends_the_waiting_command", ANY),
    case("ending_sessions_ends_their_processes", ANY),
    case(PROCESS_CASES[0], ANY),
    case(PROCESS_CASES[1], ANY),
    case(PROCESS_CASES[2], ANY),
    case(PROCESS_CASES[3], ANY),
    case(PROCESS_CASES[4], ANY),
    case(PROCESS_CASES[5], R),
    case(PROCESS_CASES[6], R),
    case(PROCESS_CASES[7], R),
    case(PROCESS_CASES[8], R),
    case(PROCESS_CASES[9], K),
    case(PROCESS_CASES[10], K),
    case(INPUT_CASES[0], ANY),
    case(INPUT_CASES[1], T),
    case(INPUT_CASES[2], T),
    case(INPUT_CASES[3], T),
    case(INPUT_CASES[4], T),
    case(INPUT_CASES[5], T),
    case(INPUT_CASES[6], C),
    case(INPUT_CASES[7], needs(true, true, false, false)),
    case(CONFINE_CASES[0], C),
    case(CONFINE_CASES[1], C),
    case(CONFINE_CASES[2], C),
    case(CONFINE_CASES[3], C),
    case(CONFINE_CASES[4], C),
    case(CONFINE_CASES[5], C),
];

/// What a run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The cases that ran and passed, in order.
    pub ran: Vec<&'static str>,
    /// The cases the bench could not run, in order.
    pub skipped: Vec<&'static str>,
}

/// One case by its place in [`CASES`].
fn one<B: Bench>(bench: &B, at: usize) {
    match at {
        0 => a_command_that_ends_gives_its_code_and_output(bench),
        1 => a_command_past_its_wait_is_a_process_that_is_read_and_stopped(bench),
        2 => reads_cover_the_output_once_and_report_the_end(bench),
        3 => one_more_process_than_the_limit_is_refused(bench),
        4 => a_process_belongs_to_its_session(bench),
        5 => a_stop_request_ends_the_waiting_command(bench),
        6 => ending_sessions_ends_their_processes(bench),
        7..=17 => process::case(bench, at - 7),
        18..=25 => input::case(bench, at - 18),
        _ => confine::row(bench, at - 26),
    }
}

/// Every case the bench can run, counted, each named after its function.
/// Panics on the first failure, with the case's name first.
pub fn tally<B: Bench>(bench: &B) -> Tally {
    let caps = bench.caps();
    let mut t = Tally::new();
    for (at, c) in CASES.iter().enumerate() {
        if caps.covers(c.needs) {
            t.case(c.name, || one(bench, at));
        } else {
            t.skip(c.name, caps.lacks(c.needs));
        }
    }
    t
}

/// Run every case the bench can; a failed case panics with its name.
/// Every case either ran or was skipped for a capability the bench
/// lacks.
pub fn run_all<B: Bench>(bench: &B) -> Report {
    let t = tally(bench);
    let caps = bench.caps();
    let absent = ["real", "confines", "terminal", "clock"];
    let absent: Vec<&str> = absent.into_iter().filter(|n| !caps.has(n)).collect();
    check_tally(&t, CASES.len(), &absent).unwrap_or_else(|e| panic!("shell contract: {e}"));
    let skipped: Vec<&str> = t.skipped.iter().map(|(n, _)| *n).collect();
    let ran = CASES
        .iter()
        .map(|c| c.name)
        .filter(|n| !skipped.contains(n));
    Report {
        ran: ran.collect(),
        skipped,
    }
}

/// Every case the bench can run, in order: [`run_all`].
pub fn run<B: Bench>(bench: &B) {
    run_all(bench);
}

#[cfg(test)]
mod canary;
