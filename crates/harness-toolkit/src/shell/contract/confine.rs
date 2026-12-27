// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The confinement rows of the exec contract, run when the bench says its
//! backend confines: a failing confinement program runs nothing, a
//! secret in the backend's own environment never reaches a command, the
//! refusals of one call are capped, `confined` says the enforcement, and
//! the protected places of a writable folder stay out of reach.

use super::super::refused::{keep, lines, REFUSED_MAX};
use super::super::{confine, Enforcement, ExecBackend, Ran, RUNNER_FAILED};
use super::{command, session, Bench, LONG, QUICK};
use crate::files::protect::{home_secrets, never_for};
use harness_core::contract::Tally;
use harness_core::shell::errors as code;

/// Writes into a folder's hooks: a confining backend must refuse it.
pub const PROTECTED: &str = "echo x > .git/hooks/pre-commit";
/// Prints the command's environment.
pub const ENV: &str = "env";
/// The value the bench plants; it must never be seen.
pub const PLANTED: &str = "planted-7f3a";

/// The rows' names, in order.
pub const CONFINE_CASES: &[&str] = &[
    "runner_failure_runs_nothing",
    "planted_secret_is_not_in_a_commands_environment",
    "refusals_are_capped_at_eight",
    "confined_equals_full_enforcement",
    "confinement_lists_the_protected_places",
    "a_change_to_a_protected_place_fails_and_changes_nothing",
];

/// A confinement program that fails is `shell.unconfined` with its own
/// sentence, and nothing runs.
pub fn runner_failure_runs_nothing<B: Bench>(bench: &B) {
    let x = bench.backend();
    bench.break_runner(&x);
    let ran = bench.wait(x.run(&command("s1", 1, QUICK, LONG)));
    let e = ran.expect_err("a broken confinement program runs nothing");
    assert_eq!(
        (e.code, e.message.as_str()),
        (code::UNCONFINED, RUNNER_FAILED)
    );
    assert!(x.processes(&session("s1")).is_empty());
}

/// A secret in the backend's own environment is not in a command's.
pub fn planted_secret_is_not_in_a_commands_environment<B: Bench>(bench: &B) {
    let x = bench.backend();
    bench.plant(&x, "API_TOKEN", PLANTED);
    match bench.wait(x.run(&command("s1", 1, ENV, LONG))) {
        Ok(Ran::Exited { output, .. }) => {
            assert!(output.text.contains("PATH="), "env prints the environment");
            assert!(!output.text.contains(PLANTED), "the planted secret leaked");
        }
        other => panic!("env must end: {other:?}"),
    }
}

/// A call's refusals are reported to the tool, which keeps the first
/// eight and shows three and a count.
pub fn refusals_are_capped_at_eight<B: Bench>(bench: &B) {
    let x = bench.backend();
    bench.refuse_many(&x, 10);
    let c = command("s1", 1, QUICK, LONG);
    let _ = bench.wait(x.run(&c));
    let all = x.refused(&c.session, &c.call);
    assert!(all.len() >= 10, "the backend reports each refusal");
    let (kept, total) = keep(all);
    assert_eq!(kept.len(), REFUSED_MAX);
    let shown = lines(&kept, total);
    assert_eq!(shown.len(), 4);
    assert_eq!(shown[3], format!("and {} more", total - 3));
    assert!(x.refused(&c.session, &c.call).is_empty(), "asked once");
}

/// `confined` is true exactly when the enforcement is full.
pub fn confined_equals_full_enforcement<B: Bench>(bench: &B) {
    let x = bench.backend();
    assert_eq!(x.confined(), x.enforcement() == Enforcement::Full);
}

/// The confinement a command gets keeps the engine's places, a writable
/// folder's protected places and, for a full backend, the home folder's
/// secrets out of reach, and none of them is writable.
pub fn confinement_lists_the_protected_places<B: Bench>(bench: &B) {
    let x = bench.backend();
    let c = confine(&x, vec!["f1".into()], false);
    for place in x.never().iter().chain(&never_for("f1")) {
        assert!(c.never.contains(place), "{place} must be out of reach");
    }
    if x.enforcement() == Enforcement::Full {
        assert!(home_secrets().iter().all(|s| c.never.contains(s)));
    }
    assert!(c.never.iter().all(|n| !c.writable.contains(n)));
}

/// A command that writes into a protected place fails, and the backend or
/// its output says it was refused.
pub fn a_change_to_a_protected_place_fails_and_changes_nothing<B: Bench>(bench: &B) {
    let x = bench.backend();
    let mut c = command("s1", 1, PROTECTED, LONG);
    c.confinement = confine(&x, vec!["f1".into()], false);
    let ran = bench.wait(x.run(&c));
    let refused = x.refused(&c.session, &c.call);
    match ran {
        Ok(Ran::Exited { code, output }) => {
            assert_ne!(code, Some(0), "the write must fail");
            let said = super::super::refused::infer(code, &output.text);
            assert!(!refused.is_empty() || said.is_some(), "{output:?}");
        }
        Err(e) => assert_eq!(e.code, code::UNCONFINED),
        other => panic!("the write must end: {other:?}"),
    }
    assert!(bench.unchanged(&x, "f1", ".git/hooks/pre-commit"));
}

/// Every row over `bench`, into `t`.
pub(super) fn rows<B: Bench>(bench: &B, t: &mut Tally) {
    t.case(CONFINE_CASES[0], || runner_failure_runs_nothing(bench));
    t.case(CONFINE_CASES[1], || {
        planted_secret_is_not_in_a_commands_environment(bench)
    });
    t.case(CONFINE_CASES[2], || refusals_are_capped_at_eight(bench));
    t.case(CONFINE_CASES[3], || confined_equals_full_enforcement(bench));
    t.case(CONFINE_CASES[4], || {
        confinement_lists_the_protected_places(bench)
    });
    t.case(CONFINE_CASES[5], || {
        a_change_to_a_protected_place_fails_and_changes_nothing(bench)
    });
}
