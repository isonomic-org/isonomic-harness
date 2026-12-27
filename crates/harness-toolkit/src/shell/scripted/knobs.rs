// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted backend's knobs: how exactly it says it confines, a
//! confinement program that fails, refusals it reports, variables planted
//! in its own environment, its names and limits, a missing terminal,
//! dropped output, a stop that fails, how it sees waiting, and what it
//! was asked.

use super::super::refused::{Op, Refused};
use super::super::{env, Command, Enforcement, Limits, Typed, Typist};
use super::{lock, ScriptedExec, Step};
use harness_core::shell::is_secret_name;
use harness_core::{CallId, SessionId};
use std::collections::BTreeMap;

pub(super) struct Knobs {
    pub(super) enforcement: Option<Enforcement>,
    pub(super) runner_fails: bool,
    /// Refusals the next command reports.
    pub(super) refuse: Vec<Refused>,
    /// Refusals by call, until asked for.
    pub(super) refused: Vec<((SessionId, CallId), Vec<Refused>)>,
    pub(super) planted: Vec<(String, String)>,
    pub(super) limits: Limits,
    pub(super) named: (&'static str, &'static str),
    pub(super) no_terminal: bool,
    pub(super) omit: BTreeMap<String, u64>,
    pub(super) stop_fails: bool,
    pub(super) exact_waiting: bool,
    /// The clock moves only when the test moves it.
    pub(super) hold: bool,
    pub(super) writes: Vec<(SessionId, String, Typed, Typist)>,
    pub(super) peeks: Vec<(SessionId, String)>,
    pub(super) heards: Vec<SessionId>,
}

impl Default for Knobs {
    fn default() -> Self {
        Self {
            enforcement: None,
            runner_fails: false,
            refuse: Vec::new(),
            refused: Vec::new(),
            planted: Vec::new(),
            limits: Limits::DEFAULT,
            named: ("sh", "Linux"),
            no_terminal: false,
            omit: BTreeMap::new(),
            stop_fails: false,
            exact_waiting: true,
            hold: false,
            writes: Vec::new(),
            peeks: Vec::new(),
            heards: Vec::new(),
        }
    }
}

impl ScriptedExec {
    /// Say the backend applies confinements this exactly. `confined()`
    /// does not change: a cell told `Partial` breaks the contract.
    pub fn enforce(&self, level: Enforcement) -> &Self {
        lock(&self.state).knobs.enforcement = Some(level);
        self
    }

    /// From now on the confinement program fails (or works again).
    pub fn runner_fails(&self, broken: bool) {
        lock(&self.state).knobs.runner_fails = broken;
    }

    /// The next command reports these refusals.
    pub fn refuse(&self, all: Vec<Refused>) {
        lock(&self.state).knobs.refuse = all;
    }

    /// The next command reports `n` refused writes.
    pub fn refuse_many(&self, n: usize) {
        let all = (0..n)
            .map(|i| {
                let target = format!("/outside/{i}");
                let line = format!("write {target}: Operation not permitted");
                Refused::observed(Op::Write, target, line)
            })
            .collect();
        self.refuse(all);
    }

    /// Put a variable in the backend's own environment.
    pub fn plant(&self, name: &str, value: &str) {
        let mut st = lock(&self.state);
        st.knobs.planted.push((name.into(), value.into()));
    }
}

impl ScriptedExec {
    /// What `limits()` answers and the clock applies.
    pub fn set_limits(&self, limits: Limits) -> &Self {
        lock(&self.state).knobs.limits = limits;
        self
    }

    /// What `shell()` and `platform()` answer: `sh` on `Linux` unless set.
    pub fn named(&self, shell: &'static str, platform: &'static str) -> &Self {
        lock(&self.state).knobs.named = (shell, platform);
        self
    }

    /// A command that asks for a terminal gets a plain pipe.
    pub fn no_terminal(&self, pipe: bool) -> &Self {
        lock(&self.state).knobs.no_terminal = pipe;
        self
    }

    /// The output of `command` says `n` bytes were dropped.
    pub fn omit(&self, command: &str, n: u64) -> &Self {
        lock(&self.state).knobs.omit.insert(command.into(), n);
        self
    }

    /// A stop answers `shell.stop_failed` and keeps the process.
    pub fn stop_fails(&self, fails: bool) -> &Self {
        lock(&self.state).knobs.stop_fails = fails;
        self
    }

    /// True (the default): waiting follows the step. False: it is
    /// inferred from the silence behind an open line.
    pub fn exact_waiting(&self, exact: bool) -> &Self {
        lock(&self.state).knobs.exact_waiting = exact;
        self
    }

    /// The clock moves only through [`advance`](Self::advance): a
    /// waiting read waits until the test moves it.
    pub fn hold_clock(&self, hold: bool) -> &Self {
        lock(&self.state).knobs.hold = hold;
        self
    }

    /// Every write, as `(session, process, typed, by)`.
    pub fn writes(&self) -> Vec<(SessionId, String, Typed, Typist)> {
        lock(&self.state).knobs.writes.clone()
    }

    /// Every peek, as `(session, process)`.
    pub fn peeks(&self) -> Vec<(SessionId, String)> {
        lock(&self.state).knobs.peeks.clone()
    }

    /// Every session `heard` was called for.
    pub fn heards(&self) -> Vec<SessionId> {
        lock(&self.state).knobs.heards.clone()
    }
}

impl Knobs {
    /// What `env` prints: the backend's own environment, scrubbed, then
    /// the command's.
    pub(super) fn env(&self, command: &Command) -> String {
        let mut own = vec![
            ("PATH".to_owned(), "/usr/bin:/bin".to_owned()),
            ("HOME".to_owned(), "/home/person".to_owned()),
        ];
        own.extend(self.planted.iter().cloned());
        let names: Vec<&str> = own.iter().map(|(n, _)| n.as_str()).collect();
        let kept = env::filter(&names, &[], &[]);
        let mut all: Vec<(String, String)> = Vec::new();
        let own = own.iter().filter(|(n, _)| kept.contains(&n.as_str()));
        let given = command.env.iter().filter(|(n, _)| !is_secret_name(n));
        for (n, v) in own.chain(given) {
            all.retain(|(m, _)| m != n);
            all.push((n.clone(), v.clone()));
        }
        if !all.iter().any(|(n, _)| n == "LANG" || n.starts_with("LC_")) {
            all.push(("LC_ALL".into(), "C.UTF-8".into()));
        }
        all.iter().map(|(n, v)| format!("{n}={v}\n")).collect()
    }

    /// What `command` does.
    pub(super) fn step_for(&self, script: &BTreeMap<String, Step>, command: &Command) -> Step {
        if let Some(step) = script.get(&command.command) {
            return step.clone();
        }
        if command.command == "env" {
            let output = self.env(command);
            return Step::Exit { code: 0, output };
        }
        let name = command.command.split_whitespace().next().unwrap_or("");
        Step::Exit {
            code: 127,
            output: format!("sh: {name}: command not found\n"),
        }
    }

    /// The bytes the output of `command` says were dropped.
    pub(super) fn omitted(&self, command: &str) -> u64 {
        self.omit.get(command).copied().unwrap_or(0)
    }

    /// Hand the next command's refusals to its call.
    pub(super) fn ran(&mut self, session: &SessionId, call: &CallId) {
        let all = std::mem::take(&mut self.refuse);
        if !all.is_empty() {
            self.refused.push(((session.clone(), call.clone()), all));
        }
    }

    /// The refusals of a call, once.
    pub(super) fn take(&mut self, session: &SessionId, call: &CallId) -> Vec<Refused> {
        let key = (session.clone(), call.clone());
        match self.refused.iter().position(|(k, _)| *k == key) {
            Some(i) => self.refused.remove(i).1,
            None => Vec::new(),
        }
    }
}
