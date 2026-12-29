// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Run accounting of the toolkit's contract suites: every suite counts
//! its cases on its fake, a case that fails is named, and a case whose
//! service never answers fails after a bounded time.

use harness_core::contract::{check_tally, with_wait_limit, Tally};
use harness_core::fault::FaultPlan;
use harness_toolkit::browser::{contract as browser, ScriptedSurface};
use harness_toolkit::faults::FaultyFiles;
use harness_toolkit::files::{contract as files, MemoryFs};
use harness_toolkit::grants::{contract as grants, revoking};
use harness_toolkit::shell::contract::{self as shell, Bench};
use harness_toolkit::shell::ScriptedExec;
use harness_toolkit::web::{contract as web, FakeEgress};
use harness_toolkit::MemoryGrants;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::Duration;

/// The text of a suite's panic.
fn failure(run: impl FnOnce() -> Tally) -> String {
    let payload = catch_unwind(AssertUnwindSafe(run)).expect_err("the suite must fail");
    match payload.downcast::<String>() {
        Ok(s) => *s,
        Err(p) => p.downcast_ref::<&str>().unwrap_or(&"").to_string(),
    }
}

/// `tally` ran every case of its suite and skipped none.
fn complete(t: &Tally, cases: usize, suite: &str) {
    assert_eq!(t.ran, cases, "{suite}");
    assert!(t.skipped.is_empty(), "{suite}: {:?}", t.skipped);
    check_tally(t, cases, &[]).unwrap_or_else(|e| panic!("{suite}: {e}"));
}

#[test]
fn files_contract_tally_on_the_fake() {
    let t = files::tally(MemoryFs::new);
    assert_eq!(t.ran, files::CASES);
    assert!(t.skipped.is_empty());
}

/// A scripted backend with the suite's commands and no process limit.
struct NoLimit;

impl Bench for NoLimit {
    type Backend = ScriptedExec;
    fn backend(&self) -> ScriptedExec {
        let fake = shell::scripted(ScriptedExec::host());
        fake.limit(usize::MAX);
        fake
    }
}

#[test]
fn shell_contract_fails_on_the_no_limit_canary() {
    let text = failure(|| shell::tally(&NoLimit));
    assert!(
        text.contains("one_more_process_than_the_limit_is_refused"),
        "{text}"
    );
}

#[test]
fn contract_case_times_out_in_bounded_time() {
    let plan = Arc::new(FaultPlan::new());
    plan.hang("read");
    let make = || FaultyFiles {
        inner: MemoryFs::new(),
        plan: plan.clone(),
    };
    let limit = Duration::from_millis(200);
    let text = with_wait_limit(limit, || failure(|| files::tally(make)));
    // The first case reads through a link: it is the one that fails.
    let want = "links_are_per_app_and_checked_at_every_call: did not finish, at ";
    assert!(text.starts_with(want), "{text}");
    assert_eq!(plan.hits("read"), 1, "one read hung, and the suite stopped");
}

#[test]
fn every_suite_tally_is_complete_on_its_fake() {
    complete(&files::tally(MemoryFs::new), files::CASES, "files");
    let reads = files::tally_reads(MemoryFs::new);
    complete(&reads, files::READ_CASES, "files reads");
    let cell = shell::tally(&shell::ScriptedCell);
    assert_eq!(cell.ran + cell.skipped.len(), shell::CASES.len(), "shell");
    let egress = web::tally(FakeEgress::new);
    complete(&egress, web::EGRESS_CASES, "web egress");
    let surface = browser::tally(ScriptedSurface::new);
    complete(&surface, browser::CASES_RUN, "browser");
    complete(&grants::tally(MemoryGrants::new), grants::CASES, "grants");
    let revoked = revoking::tally(MemoryGrants::new, MemoryGrants::issue, MemoryGrants::revoke);
    complete(&revoked, revoking::CASES, "grants revoking");
}

#[test]
fn the_counts_are_the_suites_cases() {
    assert_eq!(files::CASES, 15);
    assert_eq!(files::READ_CASES, 6);
    assert_eq!(shell::CASES.len(), 32);
    assert_eq!(web::EGRESS_CASES, 8);
}
