// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The suite every [`Desktop`] passes: 14 checks, each after a reset to
//! the start scene. The scripted desktop passes it here; an engine runs
//! it over its helper and a test app, and asserts the backend `host`, a
//! complete report and 14 passed, so a suite that never reached the
//! helper cannot pass.
//!
//! The start scene: a plain app `Notes` (`org.example.notes`) in front
//! with the window `Shopping` holding `button "New"`, `textbox "Title" =
//! "Milk"`, a secure `textbox "Password"` whose real value is `hunter2`,
//! `text "2 items"`, and a dialog with `button "Close"` that Escape
//! closes; an excluded app `Keys` (`org.example.keys`) with a window
//! `Bank login`; a protected app; the clipboard holding `old`.

mod act;
mod pictures;
mod read;

use super::{Desktop, Front, ScreenAction, ScreenAsk, ScreenView, Spot};
use crate::SenseResult;
use harness_core::future::BoxFuture;
use harness_core::{CallId, SessionId};

pub use harness_core::contract::wait;

/// The plain app of the start scene.
pub const NOTES: &str = "org.example.notes";
/// The excluded app of the start scene.
pub const KEYS: &str = "org.example.keys";

/// What the suite needs beside the desktop: a way to set the scene. The
/// fake implements it; the engine implements it over a test app it starts.
pub trait Bench: Send + Sync {
    /// The desktop under test.
    fn desktop(&self) -> &dyn Desktop;
    /// Back to the start scene; a new session id.
    fn reset(&self) -> SessionId;
    /// Change the plain app's window so its state moves and element 1 is gone.
    fn change_window(&self);
    /// Put a concealed entry with this text on the clipboard.
    fn conceal_clipboard(&self, text: &str);
    /// Inputs sent to apps since `reset`.
    fn sent(&self) -> usize;
    /// Calls the backend has received since `reset`.
    fn calls(&self) -> usize;
}

/// How one check ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It held.
    Passed,
    /// It did not, and why.
    Failed(String),
    /// Not run on this backend, and why.
    Skipped(&'static str),
}

/// One check of a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// From 1.
    pub n: u8,
    /// Its name in [`CHECKS`].
    pub name: &'static str,
    /// How it ended.
    pub outcome: Outcome,
}

/// A run of the suite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// [`Desktop::backend`].
    pub backend: &'static str,
    /// Every check, in order.
    pub checks: Vec<Check>,
}

impl Report {
    /// How many passed.
    pub fn passed(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.outcome == Outcome::Passed)
            .count()
    }

    /// The numbers of the checks that failed.
    pub fn failed(&self) -> Vec<u8> {
        let failed = self
            .checks
            .iter()
            .filter(|c| matches!(c.outcome, Outcome::Failed(_)));
        failed.map(|c| c.n).collect()
    }

    /// 14 passed; or, for backend `cell`, 13 passed and check 10 skipped.
    pub fn complete(&self) -> bool {
        let skipped: Vec<u8> = (self.checks.iter())
            .filter(|c| matches!(c.outcome, Outcome::Skipped(_)))
            .map(|c| c.n)
            .collect();
        match self.backend {
            "cell" => self.passed() == 13 && skipped == [10],
            _ => self.passed() == 14 && skipped.is_empty(),
        }
    }
}

/// The names of the 14 checks, in order.
pub const CHECKS: &[&str] = &[
    "every line parses",
    "roles come from the list",
    "refs are unique in a view",
    "a secure field has no value and takes no text",
    "a ref of an earlier state is refused",
    "act after the window changed is refused",
    "an excluded app is never read or pictured",
    "a protected app takes no action",
    "a blocked key is refused in every spelling",
    "point changes no view",
    "a picture's size matches its scale",
    "coordinates outside a picture are refused",
    "an action that sends Escape is not an interruption",
    "a concealed clipboard entry is never returned",
];

/// What one check answers: `Ok(None)` passed, `Ok(Some(why))` skipped.
type Ran = Result<Option<&'static str>, String>;
type CheckFn = for<'a> fn(&'a dyn Bench, SessionId) -> BoxFuture<'a, Ran>;

const RUNS: [CheckFn; 14] = [
    read::lines_parse,
    read::roles_listed,
    read::refs_unique,
    read::secure_field,
    act::earlier_state,
    act::changed_window,
    read::excluded,
    act::protected,
    act::blocked_keys,
    read::point_still,
    pictures::scale,
    pictures::outside,
    act::escape,
    pictures::concealed,
];

/// Run every check, each after `reset`.
pub fn run<'a>(bench: &'a dyn Bench) -> BoxFuture<'a, Report> {
    Box::pin(async move {
        let mut checks = Vec::new();
        for (i, (name, f)) in CHECKS.iter().zip(RUNS).enumerate() {
            let session = bench.reset();
            let ran = f(bench, session).await;
            let outcome = match ran {
                Err(why) => Outcome::Failed(why),
                Ok(Some(why)) => Outcome::Skipped(why),
                Ok(None) if bench.calls() == 0 => {
                    Outcome::Failed("the backend was not called".into())
                }
                Ok(None) => Outcome::Passed,
            };
            checks.push(Check {
                n: i as u8 + 1,
                name,
                outcome,
            });
        }
        Report {
            backend: bench.desktop().backend(),
            checks,
        }
    })
}

/// That a result is refused with `code`.
pub(crate) fn refused<T>(r: SenseResult<T>, code: &str, what: &str) -> Result<(), String> {
    match r {
        Err(e) if e.code == code => Ok(()),
        Err(e) => Err(format!("{what}: {} instead of {code}", e.code)),
        Ok(_) => Err(format!("{what}: answered instead of {code}")),
    }
}

/// A failed backend call, as a check's failure.
pub(crate) fn failed<T>(r: SenseResult<T>, what: &str) -> Result<T, String> {
    r.map_err(|e| format!("{what}: {e}"))
}

/// A read of the plain app.
async fn notes(b: &dyn Bench, s: &SessionId) -> Result<ScreenView, String> {
    failed(b.desktop().read(s, Some(NOTES)).await, "read")
}

/// The ref of the first line of `view` that starts with `start`.
fn ref_of(view: &ScreenView, start: &str) -> Result<String, String> {
    let line = view
        .text
        .lines()
        .find(|l| l.trim_start().starts_with(start));
    let r = line
        .and_then(|l| l.split("[ref=").nth(1))
        .and_then(|r| r.strip_suffix(']'));
    r.map(str::to_owned)
        .ok_or_else(|| format!("no ref on {start}"))
}

/// An ask on the plain app's view.
fn ask(
    s: &SessionId,
    state: u64,
    action: ScreenAction,
    spot: Option<Spot>,
    text: &str,
) -> ScreenAsk {
    ScreenAsk {
        session: s.clone(),
        call: CallId::new("call_contract"),
        state,
        app: None,
        action,
        spot,
        text: text.into(),
        to: None,
        front: Front::Never,
        batch: None,
    }
}
