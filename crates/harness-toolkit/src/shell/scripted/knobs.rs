// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted backend's knobs for the confinement rows: how exactly it
//! says it confines, a confinement program that fails, refusals it
//! reports, and variables planted in its own environment.

use super::super::refused::{Op, Refused};
use super::super::{env, Enforcement};
use super::{lock, ScriptedExec};
use harness_core::{CallId, SessionId};

#[derive(Default)]
pub(super) struct Knobs {
    pub(super) enforcement: Option<Enforcement>,
    pub(super) runner_fails: bool,
    /// Refusals the next command reports.
    pub(super) refuse: Vec<Refused>,
    /// Refusals by call, until asked for.
    pub(super) refused: Vec<((SessionId, CallId), Vec<Refused>)>,
    pub(super) planted: Vec<(String, String)>,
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

impl Knobs {
    /// What `env` prints: the backend's own environment, scrubbed.
    pub(super) fn env(&self) -> String {
        let mut own = vec![
            ("PATH".to_owned(), "/usr/bin:/bin".to_owned()),
            ("HOME".to_owned(), "/home/person".to_owned()),
        ];
        own.extend(self.planted.iter().cloned());
        let names: Vec<&str> = own.iter().map(|(n, _)| n.as_str()).collect();
        let kept = env::filter(&names, &[], &[]);
        let lines = own.iter().filter(|(n, _)| kept.contains(&n.as_str()));
        lines.map(|(n, v)| format!("{n}={v}\n")).collect()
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
