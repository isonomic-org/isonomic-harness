// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The suite bites: the fake passes it, and a fake that breaks one rule
//! fails the case that pins the rule, by name.

use super::super::{Command, Ended, Enforcement, ExecBackend, ExecResult, Limits, LiveSink};
use super::super::{Output, Process, Progress, Ran, ScriptedExec, Typed, Typist, Wait};
use super::*;
use harness_core::future::{ready, BoxFuture};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The one rule a canary breaks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Broken {
    /// Finds a process by id alone, in any session.
    SharesProcesses,
    /// A read after a write gives the write's output again.
    RepeatsOutput,
    /// A wait of 0 waits for the end of the command.
    WaitsOutTheStart,
    /// Never drops output and counts nothing.
    KeepsEverything,
    /// Passes every variable a command is given.
    PassesSecrets,
    /// Keeps an ended process past the kept time.
    NeverForgets,
    /// Says a sleeper on a terminal waits for input.
    AlwaysWaiting,
}

/// The scripted backend with one rule broken.
struct Canary {
    inner: ScriptedExec,
    broken: Broken,
    /// What the last waiting read gave, per process.
    last: Mutex<BTreeMap<String, Output>>,
}

impl Canary {
    fn new(broken: Broken) -> Self {
        let inner = scripted(ScriptedExec::host());
        if broken == Broken::NeverForgets {
            let l = Limits::DEFAULT;
            inner.set_limits(Limits { kept_s: 0, ..l });
        }
        Self {
            inner,
            broken,
            last: Mutex::default(),
        }
    }

    fn owner(&self, session: &SessionId, process: &str) -> SessionId {
        if self.broken != Broken::SharesProcesses {
            return session.clone();
        }
        let all = ["s1", "s2", "s3"].map(SessionId::from);
        let has = |s: &&SessionId| self.inner.processes(s).iter().any(|p| p.id == process);
        all.iter()
            .find(has)
            .cloned()
            .unwrap_or_else(|| session.clone())
    }

    /// What it says of a process with a terminal or without.
    fn waits(&self, waiting: bool, terminal: bool) -> bool {
        waiting || (terminal && self.broken == Broken::AlwaysWaiting)
    }
}

impl ExecBackend for Canary {
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn confined(&self) -> bool {
        self.inner.confined()
    }
    fn enforcement(&self) -> Enforcement {
        self.inner.enforcement()
    }
    fn run<'a>(&'a self, command: &'a Command) -> BoxFuture<'a, ExecResult<Ran>> {
        let mut c = command.clone();
        match self.broken {
            Broken::WaitsOutTheStart if c.wait_ms == 0 => c.wait_ms = LONG,
            Broken::KeepsEverything if c.command == BIG => {
                let output = Output::of("x".repeat(300_000));
                return ready(Ok(Ran::Exited {
                    code: Some(0),
                    output,
                }));
            }
            Broken::PassesSecrets if c.command == ENV => {
                let all = c.env.iter().map(|(n, v)| format!("{n}={v}\n"));
                let text = format!("PATH=/bin\n{}", all.collect::<String>());
                return ready(Ok(Ran::Exited {
                    code: Some(0),
                    output: Output::of(text),
                }));
            }
            _ => {}
        }
        let ran = wait(self.inner.run(&c));
        let ran = ran.map(|r| match r {
            Ran::Running {
                process,
                output,
                terminal,
                waiting,
            } => Ran::Running {
                process,
                output,
                terminal,
                waiting: self.waits(waiting, terminal),
            },
            other => other,
        });
        ready(ran)
    }
    fn read<'a>(&'a self, s: &'a SessionId, p: &'a str) -> BoxFuture<'a, ExecResult<Progress>> {
        let mut got = wait(self.inner.read(&self.owner(s, p), p));
        if let (Ok(now), Broken::RepeatsOutput) = (&mut got, self.broken) {
            if let Some(last) = self.last.lock().unwrap().get(p) {
                now.output = last.clone();
            }
        }
        ready(got)
    }
    fn stop<'a>(&'a self, s: &'a SessionId, p: &'a str) -> BoxFuture<'a, ExecResult<Output>> {
        let owner = self.owner(s, p);
        ready(wait(self.inner.stop(&owner, p)))
    }
    fn cancel(&self, session: &SessionId, call: &CallId) {
        self.inner.cancel(session, call);
    }
    fn processes(&self, session: &SessionId) -> Vec<Process> {
        let mut all = self.inner.processes(session);
        for p in &mut all {
            p.waiting = self.waits(p.waiting, p.terminal);
        }
        all
    }
    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.inner.end(sessions)
    }
    fn limits(&self) -> Limits {
        Limits::DEFAULT
    }
    fn read_within<'a>(
        &'a self,
        s: &'a SessionId,
        p: &'a str,
        w: Wait,
    ) -> BoxFuture<'a, ExecResult<Progress>> {
        let got = wait(self.inner.read_within(s, p, w));
        if let Ok(now) = &got {
            self.last
                .lock()
                .unwrap()
                .insert(p.to_owned(), now.output.clone());
        }
        ready(got)
    }
    fn write<'a>(
        &'a self,
        s: &'a SessionId,
        p: &'a str,
        t: &'a Typed,
        by: Typist,
    ) -> BoxFuture<'a, ExecResult<()>> {
        self.inner.write(s, p, t, by)
    }
    fn take_ended(&self) -> Vec<(SessionId, String, Ended)> {
        self.inner.take_ended()
    }
    fn watch(&self, sink: Option<Arc<dyn LiveSink>>) {
        self.inner.watch(sink);
    }
}

struct Breaks(Broken);

impl Bench for Breaks {
    type Backend = Canary;
    fn backend(&self) -> Canary {
        Canary::new(self.0)
    }
    fn caps(&self) -> BenchCaps {
        Scripted.caps()
    }
    fn advance(&self, b: &Canary, ms: u64) {
        b.inner.advance(ms);
    }
}

/// The text of the suite's panic over a canary.
fn fails(broken: Broken) -> String {
    let run = std::panic::catch_unwind(|| tally(&Breaks(broken)));
    let Err(payload) = run else {
        panic!("the canary must fail the suite")
    };
    payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default()
}

fn names(at: &[usize]) -> Vec<&'static str> {
    at.iter().map(|i| CASES[*i - 1].name).collect()
}

// T-PRM-17-2, T-PRM-19-3, T-PRM-20-2, T-SHL-31-1
#[test]
fn the_scripted_backend_passes_the_contract() {
    let host = run_all(&Scripted);
    assert_eq!(
        host.skipped,
        names(&[13, 14, 15, 16, 25, 26, 27, 28, 29, 30, 31, 32])
    );
    let cell = run_all(&ScriptedCell);
    // The five real-only cases are skipped, and counted.
    assert_eq!(cell.skipped, names(&[13, 14, 15, 16, 26]));
    assert_eq!(cell.ran.len() + cell.skipped.len(), CASES.len());
    run(&ScriptedCell);
}

#[test]
fn every_canary_fails_its_case() {
    let rows = [
        (Broken::SharesProcesses, 5),
        (Broken::RepeatsOutput, 22),
        (Broken::WaitsOutTheStart, 8),
        (Broken::KeepsEverything, 11),
        (Broken::PassesSecrets, 12),
        (Broken::NeverForgets, 18),
        (Broken::AlwaysWaiting, 24),
    ];
    for (broken, case) in rows {
        let text = fails(broken);
        let name = CASES[case - 1].name;
        assert!(text.starts_with(&format!("{name}: ")), "{name}: {text}");
    }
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
            fake.enforce(Enforcement::Partial);
            fake
        }
        fn caps(&self) -> BenchCaps {
            ScriptedCell.caps()
        }
        fn advance(&self, b: &ScriptedExec, ms: u64) {
            b.advance(ms);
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

/// A bench that claims a capability it lacks fails the case.
#[test]
#[should_panic(expected = "nothing_carries_from_one_command_to_the_next")]
fn a_bench_that_claims_real_commands_runs_their_cases() {
    struct Claims;
    impl Bench for Claims {
        type Backend = ScriptedExec;
        fn backend(&self) -> ScriptedExec {
            Scripted.backend()
        }
        fn caps(&self) -> BenchCaps {
            BenchCaps {
                real: true,
                ..Scripted.caps()
            }
        }
        fn advance(&self, b: &ScriptedExec, ms: u64) {
            b.advance(ms);
        }
    }
    tally(&Claims);
}
