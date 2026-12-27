// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The process rows of the exec contract: a wait of 0, waiting reads, the
//! output a backend keeps, the environment, fresh shells, start files,
//! stops of stubborn trees, and the silence and kept limits.

use super::super::{ExecBackend, Ran, Wait};
use super::{command, err, session, started, Bench, LONG, SHORT};
use harness_core::process::EndReason;
use harness_core::shell::{errors as code, OUTPUT_KEPT};

/// Writes a line, writes another five seconds later and ends.
pub const SLOW: &str = "echo one; sleep 5; echo two";
/// Writes 300,000 bytes and ends.
pub const BIG: &str = "head -c 300000 /dev/zero | tr '\\0' x";
/// Changes its folder and sets a variable.
pub const CARRIES: &str = "cd / && export CARRIED=yes";
/// Prints its folder and the variable [`CARRIES`] set.
pub const SHOWS: &str = "pwd; echo \"[$CARRIED]\"";
/// Ignores the polite signal and stays.
pub const STUBBORN: &str = "trap '' TERM; echo ready; sleep 600";
/// Leaves a grandchild behind its shell.
pub const GRANDCHILD: &str = "(sleep 600 &); echo ready; sleep 600";
/// What a start file prints when a shell reads it.
pub const STARTED: &str = "a-start-file-was-read";

/// A wait of 0 gives a process once the start window has passed, with
/// what the command wrote in it.
pub fn a_wait_of_zero_returns_a_process_after_the_start_window<B: Bench>(bench: &B) {
    let x = bench.backend();
    let (id, first) = started(bench.wait(x.run(&command("s1", 1, SLOW, 0))));
    assert_eq!(first.text, "one\n");
    assert!(x
        .processes(&session("s1"))
        .iter()
        .any(|p| p.id == id && p.running));
    bench.wait(x.stop(&session("s1"), &id)).unwrap();
}

/// A command that fails inside the start window is reported as ended.
pub fn a_wait_of_zero_still_reports_an_early_failure<B: Bench>(bench: &B) {
    let x = bench.backend();
    let ran = bench.wait(x.run(&command("s1", 1, super::FAILS, 0)));
    assert!(
        matches!(ran, Ok(Ran::Exited { code: Some(3), .. })),
        "{ran:?}"
    );
    assert!(x.processes(&session("s1")).is_empty());
}

/// A read that waits returns with the first new output.
pub fn a_waiting_read_returns_at_the_first_output<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let (id, _) = started(bench.wait(x.run(&command("s1", 1, SLOW, 0))));
    let p = bench
        .wait(x.read_within(&s1, &id, Wait::First(30_000)))
        .unwrap();
    assert_eq!(p.output.text, "two\n", "{p:?}");
    if p.ended.is_none() {
        bench.wait(x.stop(&s1, &id)).unwrap();
    }
}

/// A backend keeps the last 262,144 bytes of a command's output and
/// counts the rest.
pub fn the_backend_keeps_the_last_256_kib_and_counts_the_rest<B: Bench>(bench: &B) {
    let x = bench.backend();
    match bench.wait(x.run(&command("s1", 1, BIG, LONG))) {
        Ok(Ran::Exited { output, .. }) => {
            assert_eq!(output.text.len(), OUTPUT_KEPT);
            assert_eq!(output.omitted, (300_000 - OUTPUT_KEPT) as u64);
        }
        other => panic!("the command must end: {other:?}"),
    }
}

/// A variable whose name marks a secret never reaches a command, also
/// when the command asks for it; the others do.
pub fn a_secret_named_variable_never_reaches_a_command<B: Bench>(bench: &B) {
    let x = bench.backend();
    let mut c = command("s1", 1, super::ENV, LONG);
    c.env = vec![
        ("NO_COLOR".into(), "1".into()),
        ("SERVICE_AUTH".into(), "planted-auth".into()),
    ];
    match bench.wait(x.run(&c)) {
        Ok(Ran::Exited { output, .. }) => {
            assert!(output.text.contains("NO_COLOR=1"), "{}", output.text);
            assert!(output.text.contains("PATH="), "{}", output.text);
            assert!(!output.text.contains("planted-auth"), "the secret leaked");
        }
        other => panic!("env must end: {other:?}"),
    }
}

/// Nothing carries from one command to the next: not the folder, not a
/// variable.
pub fn nothing_carries_from_one_command_to_the_next<B: Bench>(bench: &B) {
    let x = bench.backend();
    let _ = bench.wait(x.run(&command("s1", 1, CARRIES, LONG)));
    match bench.wait(x.run(&command("s1", 2, SHOWS, LONG))) {
        Ok(Ran::Exited { output, .. }) => {
            assert_ne!(output.text.lines().next(), Some("/"), "the folder carried");
            assert!(output.text.contains("[]"), "the variable carried");
        }
        other => panic!("the command must end: {other:?}"),
    }
}

/// The person's start files are not read.
pub fn start_files_are_not_read<B: Bench>(bench: &B) {
    let x = bench.backend();
    bench.home_with_start_file(&x);
    match bench.wait(x.run(&command("s1", 1, super::QUICK, LONG))) {
        Ok(Ran::Exited { output, .. }) => assert!(!output.text.contains(STARTED)),
        other => panic!("the command must end: {other:?}"),
    }
}

fn stops_all<B: Bench>(bench: &B, line: &str) {
    let x = bench.backend();
    let s1 = session("s1");
    let (id, _) = started(bench.wait(x.run(&command("s1", 1, line, SHORT))));
    bench.wait(x.stop(&s1, &id)).expect("the stop must end it");
    assert_eq!(bench.alive(&x, &s1), 0, "nothing of it is left");
}

/// A stop kills a process that ignores the polite signal.
pub fn a_stop_ends_a_process_that_ignores_the_polite_signal<B: Bench>(bench: &B) {
    stops_all(bench, STUBBORN);
}

/// A stop ends the grandchildren of a process too.
pub fn a_stop_ends_grandchildren_too<B: Bench>(bench: &B) {
    stops_all(bench, GRANDCHILD);
}

/// A process silent for the silence limit is ended, and the read says
/// so with no exit code.
pub fn a_silent_process_is_ended_and_the_read_says_why<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let silence = x.limits().silence_s;
    assert!(silence > 0, "a backend has a silence limit");
    let (id, _) = started(bench.wait(x.run(&command("s1", 1, super::STAYS, SHORT))));
    bench.advance(&x, silence * 1000);
    let p = bench.wait(x.read(&s1, &id)).unwrap();
    let ended = p.ended.expect("the silent process was ended");
    assert_eq!((ended.code, ended.reason), (None, EndReason::Silence));
}

/// An ended process nobody read is forgotten after the kept time.
pub fn an_unread_ended_process_is_forgotten_after_the_kept_time<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let kept = x.limits().kept_s;
    assert!(kept > 0, "a backend forgets ended processes");
    let (id, _) = started(bench.wait(x.run(&command("s1", 1, SLOW, 0))));
    bench.advance(&x, 10_000);
    let listed = x.processes(&s1);
    assert!(
        listed.iter().any(|p| p.id == id && !p.running),
        "{listed:?}"
    );
    bench.advance(&x, kept * 1000);
    assert!(
        x.processes(&s1).is_empty(),
        "the ended process is forgotten"
    );
    assert_eq!(err(bench.wait(x.read(&s1, &id))), code::UNKNOWN_PROCESS);
}

/// The rows' names, in order.
pub const PROCESS_CASES: &[&str] = &[
    "a_wait_of_zero_returns_a_process_after_the_start_window",
    "a_wait_of_zero_still_reports_an_early_failure",
    "a_waiting_read_returns_at_the_first_output",
    "the_backend_keeps_the_last_256_kib_and_counts_the_rest",
    "a_secret_named_variable_never_reaches_a_command",
    "nothing_carries_from_one_command_to_the_next",
    "start_files_are_not_read",
    "a_stop_ends_a_process_that_ignores_the_polite_signal",
    "a_stop_ends_grandchildren_too",
    "a_silent_process_is_ended_and_the_read_says_why",
    "an_unread_ended_process_is_forgotten_after_the_kept_time",
];

/// One row by its place in [`PROCESS_CASES`].
pub(super) fn case<B: Bench>(bench: &B, at: usize) {
    match at {
        0 => a_wait_of_zero_returns_a_process_after_the_start_window(bench),
        1 => a_wait_of_zero_still_reports_an_early_failure(bench),
        2 => a_waiting_read_returns_at_the_first_output(bench),
        3 => the_backend_keeps_the_last_256_kib_and_counts_the_rest(bench),
        4 => a_secret_named_variable_never_reaches_a_command(bench),
        5 => nothing_carries_from_one_command_to_the_next(bench),
        6 => start_files_are_not_read(bench),
        7 => a_stop_ends_a_process_that_ignores_the_polite_signal(bench),
        8 => a_stop_ends_grandchildren_too(bench),
        9 => a_silent_process_is_ended_and_the_read_says_why(bench),
        _ => an_unread_ended_process_is_forgotten_after_the_kept_time(bench),
    }
}
