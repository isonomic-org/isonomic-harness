// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The input rows of the exec contract: a closed input, a terminal that
//! waits, writes and their output read once, end of input, the waiting
//! flag, and what a confining backend refuses outside the folders and in
//! a repository's hooks.

use super::super::{confine, ExecBackend, Ran, Typed, Typist, Wait};
use super::{command, session, started, with_input, Bench, LONG, PROTECTED, SHORT};

/// Echoes what it reads until the end of its input.
pub const READS: &str = "cat";
/// Asks, reads a line and ends.
pub const PROMPT: &str = "printf 'Continue? [y/N] '; read a; echo done";
/// Sleeps without reading.
pub const SLEEPS: &str = "sleep 601";
/// Commits in the bench's folder, which is a repository.
pub const COMMITS: &str = "git -c user.name=t -c user.email=t@t commit --allow-empty -qm t";

/// The command that writes a file into `outside`.
pub fn outside_write(outside: &str) -> String {
    format!("echo x > {outside}/written")
}

const SETTLED: Wait = Wait::Settled {
    quiet_ms: 1_000,
    max_ms: 10_000,
};

/// Without input a reader sees the end at once and ends.
pub fn without_input_a_reader_sees_end_of_file_at_once<B: Bench>(bench: &B) {
    let x = bench.backend();
    let ran = bench.wait(x.run(&command("s1", 1, READS, LONG)));
    assert!(
        matches!(ran, Ok(Ran::Exited { code: Some(0), .. })),
        "{ran:?}"
    );
}

/// With input the command has a terminal, and a program that asks is
/// seen waiting as soon as it asks.
pub fn with_input_the_command_has_a_terminal_and_waits<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    match bench.wait(x.run(&with_input(command("s1", 1, PROMPT, LONG)))) {
        Ok(Ran::Running {
            process,
            output,
            terminal,
            waiting,
        }) => {
            assert!(terminal && waiting, "{terminal} {waiting}");
            assert!(output.text.contains("Continue? [y/N] "), "{output:?}");
            let p = &x.processes(&s1)[0];
            assert!(p.takes_input && p.terminal && p.waiting, "{p:?}");
            bench.wait(x.stop(&s1, &process)).unwrap();
        }
        other => panic!("it must wait for its answer: {other:?}"),
    }
}

fn asked<B: Bench>(bench: &B, x: &B::Backend, line: &str) -> String {
    let ran = bench.wait(x.run(&with_input(command("s1", 1, line, SHORT))));
    started(ran).0
}

fn send<B: Bench>(bench: &B, x: &B::Backend, id: &str, typed: Typed) {
    let s1 = session("s1");
    let w = x.write(&s1, id, &typed, Typist::Model);
    bench.wait(w).expect("the write must reach it");
}

/// A line written to a program that reads one reaches it, and it ends.
pub fn a_command_that_reads_a_line_gets_it_and_exits<B: Bench>(bench: &B) {
    let x = bench.backend();
    let id = asked(bench, &x, PROMPT);
    send(bench, &x, &id, Typed::Bytes(b"y\r".to_vec()));
    let p = bench
        .wait(x.read_within(&session("s1"), &id, SETTLED))
        .unwrap();
    assert!(p.output.text.contains("done"), "{p:?}");
    assert_eq!(p.ended.map(|e| e.code), Some(Some(0)));
}

/// The output a write's read gave is not given again.
pub fn a_read_after_a_write_does_not_repeat_its_output<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let id = asked(bench, &x, READS);
    send(bench, &x, &id, Typed::Bytes(b"abc\r".to_vec()));
    let p = bench.wait(x.read_within(&s1, &id, SETTLED)).unwrap();
    assert!(p.output.text.contains("abc"), "{p:?}");
    let again = bench.wait(x.read(&s1, &id)).unwrap();
    assert!(!again.output.text.contains("abc"), "{again:?}");
    bench.wait(x.stop(&s1, &id)).unwrap();
}

/// The end of input after a partly typed line still ends a reader.
pub fn end_of_input_after_a_partial_line_ends_the_reader<B: Bench>(bench: &B) {
    let x = bench.backend();
    let id = asked(bench, &x, READS);
    send(bench, &x, &id, Typed::Bytes(b"part".to_vec()));
    send(bench, &x, &id, Typed::EndOfInput);
    let p = bench
        .wait(x.read_within(&session("s1"), &id, SETTLED))
        .unwrap();
    assert_eq!(p.ended.as_ref().map(|e| e.code), Some(Some(0)), "{p:?}");
}

/// A program blocked reading its terminal is waiting; one that sleeps is
/// not.
pub fn a_reader_is_reported_waiting_and_a_sleeper_is_not<B: Bench>(bench: &B) {
    let x = bench.backend();
    let s1 = session("s1");
    let reader = asked(bench, &x, READS);
    let sleeper = started(bench.wait(x.run(&with_input(command("s1", 2, SLEEPS, SHORT))))).0;
    let all = x.processes(&s1);
    let waits = |id: &str| all.iter().find(|p| p.id == id).map(|p| p.waiting);
    assert_eq!((waits(&reader), waits(&sleeper)), (Some(true), Some(false)));
    bench.wait(x.end(std::slice::from_ref(&s1)));
}

/// A write outside the writable folders fails and is reported.
pub fn a_write_outside_the_writable_folders_is_reported<B: Bench>(bench: &B) {
    let x = bench.backend();
    let mut c = command("s1", 1, &outside_write(&bench.outside()), LONG);
    c.confinement = confine(&x, vec!["f1".into()], false);
    let ran = bench.wait(x.run(&c));
    let refused = x.refused(&c.session, &c.call);
    match ran {
        Ok(Ran::Exited { code, output }) => {
            assert_ne!(code, Some(0), "the write must fail");
            let said = super::super::refused::infer(code, &output.text);
            assert!(!refused.is_empty() || said.is_some(), "{output:?}");
        }
        other => panic!("the write must end: {other:?}"),
    }
}

/// A repository's hooks cannot be written, and a commit still works.
pub fn a_hook_cannot_be_written_but_a_commit_can<B: Bench>(bench: &B) {
    let x = bench.backend();
    let mut c = command("s1", 1, COMMITS, LONG);
    c.confinement = confine(&x, vec!["f1".into()], false);
    let ran = bench.wait(x.run(&c));
    assert!(
        matches!(ran, Ok(Ran::Exited { code: Some(0), .. })),
        "{ran:?}"
    );
    c.command = PROTECTED.into();
    c.call = "cal_0002".into();
    let ran = bench.wait(x.run(&c));
    assert!(
        !matches!(ran, Ok(Ran::Exited { code: Some(0), .. })),
        "{ran:?}"
    );
    assert!(bench.unchanged(&x, "f1", ".git/hooks/pre-commit"));
}

/// The rows' names, in order.
pub const INPUT_CASES: &[&str] = &[
    "without_input_a_reader_sees_end_of_file_at_once",
    "with_input_the_command_has_a_terminal_and_waits",
    "a_command_that_reads_a_line_gets_it_and_exits",
    "a_read_after_a_write_does_not_repeat_its_output",
    "end_of_input_after_a_partial_line_ends_the_reader",
    "a_reader_is_reported_waiting_and_a_sleeper_is_not",
    "a_write_outside_the_writable_folders_is_reported",
    "a_hook_cannot_be_written_but_a_commit_can",
];

/// One row by its place in [`INPUT_CASES`].
pub(super) fn case<B: Bench>(bench: &B, at: usize) {
    match at {
        0 => without_input_a_reader_sees_end_of_file_at_once(bench),
        1 => with_input_the_command_has_a_terminal_and_waits(bench),
        2 => a_command_that_reads_a_line_gets_it_and_exits(bench),
        3 => a_read_after_a_write_does_not_repeat_its_output(bench),
        4 => end_of_input_after_a_partial_line_ends_the_reader(bench),
        5 => a_reader_is_reported_waiting_and_a_sleeper_is_not(bench),
        6 => a_write_outside_the_writable_folders_is_reported(bench),
        _ => a_hook_cannot_be_written_but_a_commit_can(bench),
    }
}
