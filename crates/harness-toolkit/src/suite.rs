// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this crate's contract suites share: the step of a counted suite,
//! the record of a suite run by rows ([`Ran`]), the row runner, and a way
//! to run one tool call through its access step.

use harness_core::contract::{wait, Tally};
use harness_core::{AppId, Block, CallId, SessionId, Value};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// Run `case` as the case `name` of `t` and give back what it returns,
/// for a suite whose cases go on from what an earlier case left.
pub(crate) fn step<T>(t: &mut Tally, name: &'static str, case: impl FnOnce() -> T) -> T {
    let mut out = None;
    t.case(name, || out = Some(case()));
    out.expect("a case that ran gives its value")
}

/// What a suite run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// Rows that ran and passed, in suite order.
    pub rows: Vec<&'static str>,
    /// Rows not run, with the bench method that said it cannot.
    pub skipped: Vec<(&'static str, &'static str)>,
}

impl Ran {
    /// Panics unless every row of `all` is in `rows` or `skipped`, the
    /// skipped rows are exactly `may_skip`, and the canary row (the first
    /// of `all`) ran.
    pub fn assert_complete(&self, all: &[&str], may_skip: &[&str]) {
        let canary = all[0];
        assert!(
            self.rows.contains(&canary),
            "the canary {canary} did not run"
        );
        assert!(!may_skip.contains(&canary), "the canary cannot be skipped");
        for row in all {
            let ran = self.rows.contains(row);
            let skipped = self.skipped.iter().any(|(r, _)| r == row);
            assert!(ran || skipped, "row {row} neither ran nor was skipped");
            assert_eq!(
                skipped,
                may_skip.contains(row),
                "row {row}: skipped is {skipped}"
            );
        }
    }

    /// Note a row: run, or skipped because of `needs`.
    pub(crate) fn row(&mut self, name: &'static str, needs: Option<&'static str>) {
        match needs {
            None => self.rows.push(name),
            Some(method) => self.skipped.push((name, method)),
        }
    }
}

/// One row: its name and the check, which answers the bench method that
/// could not arrange it, or `None` when it ran and passed.
pub(crate) type Row<B> = (&'static str, fn(&Arc<B>) -> Option<&'static str>);

/// Run each row over a new bench; a failed row panics with its name first.
pub(crate) fn run_rows<B>(ran: &mut Ran, rows: Vec<Row<B>>, make: &impl Fn() -> B) {
    for (name, check) in rows {
        let bench = Arc::new(make());
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&bench)));
        match out {
            Ok(needs) => ran.row(name, needs),
            Err(e) => std::panic::resume_unwind(Box::new(format!("{name}: {}", reason(&*e)))),
        }
    }
}

/// The text of a panic payload.
pub(crate) fn reason(e: &(dyn std::any::Any + Send)) -> String {
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

/// A call context of app `chat`, session `s1`.
pub(crate) fn ctx(now: u64, approved: bool) -> ToolCtx {
    ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved,
    }
}

/// Run a call through its access step, then the call itself, as an
/// allowed call runs.
pub(crate) fn run_tool(tool: &Arc<dyn Tool>, input: &Value, cx: &ToolCtx) -> ToolDone {
    if let Some(access) = tool.access(input, cx) {
        if let Err(done) = wait(access) {
            return done;
        }
    }
    match wait(tool.call(input, cx)) {
        ToolOutput::Done(done) => done,
        ToolOutput::Ask(_) => panic!("the call asked a question"),
    }
}

/// The text a result shows the model.
pub(crate) fn text_of(done: &ToolDone) -> String {
    done.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// What a run of a service suite did: the cases that ran and passed, and
/// the cases the bench declined, each with the reason it gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Cases that ran and passed, in suite order.
    pub ran: Vec<&'static str>,
    /// Cases the bench declined: the case and why.
    pub skipped: Vec<(&'static str, &'static str)>,
}

/// Run each case the bench can run, in order; a failed case panics with
/// its name first. `can` answers whether the bench runs a case.
pub(crate) fn run_cases(
    cases: &[&'static str],
    can: impl Fn(&str) -> bool,
    case: impl Fn(&'static str),
) -> Report {
    let mut report = Report::default();
    for name in cases {
        if !can(name) {
            report.skipped.push((name, "the bench cannot run it"));
            continue;
        }
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(name)));
        if let Err(e) = out {
            std::panic::resume_unwind(Box::new(format!("{name}: {}", reason(&*e))));
        }
        report.ran.push(name);
    }
    report
}
