// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The suite every [`Desktop`](crate::screen::Desktop)'s watch passes: 15
//! cases, each after a reset to the start scene of
//! [`crate::screen::contract`]. It reuses that suite's [`Report`],
//! [`Check`], [`Outcome`] and [`wait`]. A run is complete when all 15
//! passed ([`complete`]); no case may be skipped. The engine runs both
//! suites over its helper and requires the backend `host`.

mod cases;
mod later;

use crate::screen::contract::Bench;
use crate::watch::{GlanceAsk, WatchEnd, WatchSink};
use harness_core::future::BoxFuture;
use harness_core::SessionId;

pub use crate::screen::contract::{wait, Check, Outcome, Report};

/// What the watch suite needs beside the screen suite's bench.
pub trait WatchBench: Bench {
    /// Show this window in front, in the plain app.
    fn show(&self, title: &str, lines: &[&str]);
    /// Report a focus change of the window in front.
    fn emit_focus(&self);
    /// Report a text change of the window in front.
    fn emit_text(&self);
    /// Let this much time pass.
    fn advance(&self, ms: u64);
    /// Glances taken since `reset`.
    fn glances(&self) -> u32;
    /// How many glances the session's ring holds.
    fn ring_len(&self, s: &SessionId) -> usize;
    /// Put accessibility in the restart state.
    fn set_restart(&self);
    /// Make the eye mark fail.
    fn break_indicator(&self);
    /// Put a pointing mark with this label over the window in front,
    /// which then has no tree.
    fn mark(&self, label: &str);
}

/// The names of the 15 cases, in order.
pub const CASES: &[&str] = &[
    "a glance carries no ref",
    "a glance keeps to its cap",
    "an excluded app is never read",
    "no events, no glances",
    "a focus change gives one glance",
    "a watch needs its mark",
    "the eye mark follows the watch",
    "a pause drops the ring and stops glances",
    "recall marks the past",
    "a new exclusion drops kept glances",
    "forget ends the watch and drops the ring",
    "overlays are hidden from sharing by default",
    "restart refuses every call",
    "calls of one session do not overlap",
    "own overlays stay out of own captures",
];

/// What one case answers: `Ok(())` passed.
type Ran = Result<(), String>;
type CaseFn = for<'a> fn(&'a dyn WatchBench, SessionId) -> BoxFuture<'a, Ran>;

const RUNS: [CaseFn; 15] = [
    cases::no_ref,
    cases::cap,
    cases::excluded,
    cases::no_events,
    cases::one_glance,
    cases::needs_mark,
    cases::eye,
    cases::pause,
    later::recall,
    later::new_exclusion,
    later::forget,
    later::share,
    later::restart,
    later::no_overlap,
    later::own_overlays,
];

/// Run every case, each after `reset`.
pub fn run<'a>(bench: &'a dyn WatchBench) -> BoxFuture<'a, Report> {
    Box::pin(async move {
        let mut checks = Vec::new();
        for (i, (name, f)) in CASES.iter().zip(RUNS).enumerate() {
            let session = bench.reset();
            let outcome = match f(bench, session).await {
                Err(why) => Outcome::Failed(why),
                Ok(()) if bench.calls() == 0 => {
                    Outcome::Failed("the backend was not called".into())
                }
                Ok(()) => Outcome::Passed,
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

/// Whether a run of this suite is complete: all 15 passed.
pub fn complete(report: &Report) -> bool {
    report.checks.len() == CASES.len() && report.passed() == CASES.len()
}

/// A glance as a turn asks for one.
fn on_ask(cap: usize) -> GlanceAsk {
    GlanceAsk {
        cap,
        reuse_ms: 0,
        flash: false,
    }
}

/// A sink that hears nothing the suite needs.
struct Quiet;

impl WatchSink for Quiet {
    fn ended(&self, _: &SessionId, _: &str, _: &str, _: WatchEnd) {}
}

/// Start a watch of `s`.
async fn start(b: &dyn WatchBench, s: &SessionId) -> Ran {
    let c = harness_core::CaptureId::new("cap_contract");
    let sink = std::sync::Arc::new(Quiet);
    let r = b.desktop().watch(s, &c, sink).await;
    r.map_err(|e| format!("watch: {e}"))
}

/// That a condition holds.
fn hold(ok: bool, why: &str) -> Ran {
    match ok {
        true => Ok(()),
        false => Err(why.into()),
    }
}
