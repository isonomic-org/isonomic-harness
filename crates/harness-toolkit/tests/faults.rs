// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fault wrappers: with an empty plan a wrapped service passes its
//! suite as the service behind it does; a planned fault returns the kit's
//! own kind of failure, never completes, or panics naming the operation.

use harness_core::contract::wait;
use harness_core::fault::FaultPlan;
use harness_core::kits::web_errors;
use harness_core::AppId;
use harness_toolkit::faults::{FaultyEgress, FaultyExec, FaultyFiles, FAULT};
use harness_toolkit::files::{contract as files, FileSystem, MemoryFs, Place};
use harness_toolkit::shell::contract::{self as shell, Bench};
use harness_toolkit::shell::ScriptedExec;
use harness_toolkit::web::{contract as web, Egress, FakeEgress};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

/// A scripted backend behind a plan the test holds.
struct Planned(Arc<FaultPlan>);

impl Bench for Planned {
    type Backend = FaultyExec<ScriptedExec>;
    fn backend(&self) -> Self::Backend {
        FaultyExec {
            inner: shell::scripted(ScriptedExec::host()),
            plan: self.0.clone(),
        }
    }
}

fn panic_text(run: impl FnOnce()) -> String {
    let payload = catch_unwind(AssertUnwindSafe(run)).expect_err("it must fail");
    payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn wrapped_services_with_no_fault_pass_their_suites() {
    files::run(|| FaultyFiles::new(MemoryFs::new()));
    web::egress(|| FaultyEgress::new(FakeEgress::new()));
    let plan = Arc::new(FaultPlan::new());
    shell::run(&Planned(plan.clone()));
    assert!(plan.calls("run") > 0);
    assert_eq!(plan.hits("run"), 0);
}

#[test]
fn a_planned_failure_is_the_kits_own_kind() {
    let fs = FaultyFiles::new(MemoryFs::new());
    fs.inner.link("chat", "f1", "Design", false);
    fs.inner.put("f1", "a.md", "a");
    let at = Place {
        app: AppId::from("chat"),
        folder: "f1".into(),
        label: "Design".into(),
        read_only: false,
        path: "a.md".into(),
    };
    fs.plan.fail_n("read", 1);
    assert_eq!(wait(fs.read(&at, 100)).unwrap_err().code, FAULT);
    assert_eq!(wait(fs.read(&at, 100)).as_deref(), Ok("a"));
    let egress = FaultyEgress::new(FakeEgress::new());
    egress.plan.always_fail("check");
    let refused = wait(egress.check(&AppId::from("chat"), "https://example.org/"));
    assert_eq!(refused.unwrap_err().code, web_errors::FAILED);
    // The exec suite's first case meets the failure and is named.
    let plan = Arc::new(FaultPlan::new());
    plan.fail_n("run", 1);
    let text = panic_text(|| {
        shell::tally(&Planned(plan.clone()));
    });
    assert!(
        text.starts_with("a_command_that_ends_gives_its_code_and_output: "),
        "{text}"
    );
}

#[test]
fn a_planned_panic_names_the_operation() {
    let egress = FaultyEgress::new(FakeEgress::new());
    egress.plan.panic_once("read");
    let at = wait(egress.check(&AppId::from("chat"), "https://example.org/"));
    let at = at.expect("a public address");
    let text = panic_text(|| {
        let _ = wait(egress.read(&at, harness_toolkit::web::Chosen::Model));
    });
    assert_eq!(text, "fault plan: read");
    assert_eq!(
        (egress.plan.calls("read"), egress.plan.hits("read")),
        (1, 1)
    );
}
