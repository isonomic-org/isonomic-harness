// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted backend's benches: what each of the suite's commands
//! does on the fake, and the two benches the fake passes the suite on.

use super::super::{ScriptedExec, Step};
use super::{Bench, BenchCaps, BIG, FAILS, PROMPT, PROTECTED, QUICK, READS, SILENT, SLEEPS};
use super::{SLOW, STAYS, TALKS};
use harness_core::SessionId;

fn exit(code: i32, output: impl Into<String>) -> Step {
    Step::Exit {
        code,
        output: output.into(),
    }
}

fn stay(first: &str, later: &[&str], exit: Option<i32>) -> Step {
    Step::Stay {
        first: first.into(),
        later: later.iter().map(|s| s.to_string()).collect(),
        exit,
    }
}

/// Tell a scripted backend what the suite's commands do.
pub fn scripted(fake: ScriptedExec) -> ScriptedExec {
    fake.on(QUICK, exit(0, "hello\n"));
    fake.on(FAILS, exit(3, "oops\n"));
    fake.on(STAYS, stay("one\n", &[], None));
    fake.on(TALKS, stay("one\n", &["two\n"], Some(0)));
    fake.on(
        SILENT,
        Step::Hang {
            output: String::new(),
        },
    );
    fake.on(
        SLOW,
        Step::Timed {
            first: "one\n".into(),
            later: vec![(5_000, "two\n".into())],
            exit: Some((5_000, 0)),
        },
    );
    fake.on(BIG, exit(0, "x".repeat(300_000)));
    fake.on(READS, Step::Reads { exit: 0 });
    fake.on(
        PROMPT,
        Step::Prompt {
            first: "Continue? [y/N] ".into(),
            replies: vec![("y".into(), "done\n".into())],
            exit: Some(0),
        },
    );
    fake.on(SLEEPS, stay("", &[], None));
    fake
}

/// What the fake's benches can do: a clock it moves and a terminal.
const FAKE: BenchCaps = BenchCaps {
    real: false,
    confines: false,
    terminal: true,
    clock: true,
};

/// The scripted backend's bench.
pub struct Scripted;

impl Bench for Scripted {
    type Backend = ScriptedExec;

    fn backend(&self) -> ScriptedExec {
        scripted(ScriptedExec::host())
    }

    fn caps(&self) -> BenchCaps {
        FAKE
    }

    fn advance(&self, backend: &ScriptedExec, ms: u64) {
        backend.advance(ms);
    }

    fn alive(&self, backend: &ScriptedExec, session: &SessionId) -> usize {
        backend.alive_in(session)
    }
}

/// The scripted backend that confines exactly, with its knobs.
pub struct ScriptedCell;

impl Bench for ScriptedCell {
    type Backend = ScriptedExec;

    fn backend(&self) -> ScriptedExec {
        let fake = scripted(ScriptedExec::cell());
        let refused = "sh: .git/hooks/pre-commit: Operation not permitted\n";
        fake.on(PROTECTED, exit(1, refused));
        let outside = super::outside_write(&self.outside());
        let refused = format!("sh: {}/written: Operation not permitted\n", self.outside());
        fake.on(&outside, exit(1, refused));
        fake
    }

    fn caps(&self) -> BenchCaps {
        BenchCaps {
            confines: true,
            ..FAKE
        }
    }

    fn confines(&self) -> bool {
        true
    }

    fn advance(&self, backend: &ScriptedExec, ms: u64) {
        backend.advance(ms);
    }

    fn alive(&self, backend: &ScriptedExec, session: &SessionId) -> usize {
        backend.alive_in(session)
    }

    fn break_runner(&self, backend: &ScriptedExec) {
        backend.runner_fails(true);
    }

    fn plant(&self, backend: &ScriptedExec, name: &str, value: &str) {
        backend.plant(name, value);
    }

    fn refuse_many(&self, backend: &ScriptedExec, n: usize) {
        backend.refuse_many(n);
    }
}
