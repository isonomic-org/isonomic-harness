// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell kit (`docs/kits.md`): the backend the three tools run
//! commands through, and what they hand it. A command starts in a linked
//! folder, runs with its input closed, and either ends within its wait or
//! stays on as a process the session reads and stops.

pub mod contract;
pub mod danger;
pub mod env;
pub mod floor;
pub mod hidden;
pub mod refused;
mod scripted;
mod text;
mod tools;

pub use scripted::{ScriptedExec, Step};
pub use text::fit;
pub use tools::{shell_kit, ShellTool, DEFAULT_CAP, MIN_CAP};

use harness_core::future::BoxFuture;
use harness_core::{AppId, CallId, SessionId};

/// What a backend gives, with `shell.unconfined`, when its confinement
/// program fails: nothing ran, and it is no exit code.
pub const RUNNER_FAILED: &str = "The confined place could not be started, so nothing was run.";

/// How exactly a backend applies a [`Confinement`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enforcement {
    /// Exactly: a command touches only what was mounted for it.
    Full,
    /// In part: some limits hold, not all.
    Partial,
    /// Not at all: the command runs as the person.
    None,
}

impl Enforcement {
    /// Its word, for a result's meta.
    pub fn as_str(self) -> &'static str {
        match self {
            Enforcement::Full => "full",
            Enforcement::Partial => "partial",
            Enforcement::None => "none",
        }
    }
}

/// What a command may reach, worked out from the app's grants and handed
/// to the backend with every command. A backend that cannot apply it runs
/// nothing (`shell.unconfined`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Confinement {
    /// The linked folders the command may write, by id.
    pub writable: Vec<String>,
    /// The places the command may neither read nor write, whatever is
    /// granted: the engine's own, as [`ExecBackend::never`] names them.
    pub never: Vec<String>,
    /// Whether the network is allowed.
    pub network: bool,
}

/// The confinement of a command that may write `writable` (folder ids):
/// the backend's own places, each writable folder's protected places
/// ([`crate::files::protect::never_for`]), and for a backend that confines
/// exactly the home folder's secrets.
pub fn confine(backend: &dyn ExecBackend, writable: Vec<String>, network: bool) -> Confinement {
    use crate::files::protect;
    let mut never = backend.never();
    never.extend(writable.iter().flat_map(|f| protect::never_for(f)));
    if backend.enforcement() == Enforcement::Full {
        never.extend(protect::home_secrets());
    }
    Confinement {
        writable,
        never,
        network,
    }
}

/// One command to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The session it runs for.
    pub session: SessionId,
    /// The call that runs it.
    pub call: CallId,
    /// The session's app.
    pub app: AppId,
    /// The linked folder it starts in, by id.
    pub folder: String,
    /// The path inside that folder; empty for the folder itself.
    pub dir: String,
    /// The command line, whole.
    pub command: String,
    /// How long to wait for it to end, in milliseconds. A command still
    /// running then stays on as a process.
    pub wait_ms: u64,
    /// What it may reach.
    pub confinement: Confinement,
}

/// Output a backend hands over: standard output and standard error, in
/// the order they were written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// The text kept.
    pub text: String,
    /// Bytes the backend dropped because it keeps only so much.
    pub omitted: u64,
}

impl Output {
    /// Output with nothing dropped.
    pub fn of(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            omitted: 0,
        }
    }
}

/// How a command's foreground wait ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ran {
    /// It ended. `code` is `None` when a signal ended it.
    Exited {
        /// The exit code.
        code: Option<i32>,
        /// Everything it wrote.
        output: Output,
    },
    /// Still running at the deadline: it stays on as a process.
    Running {
        /// The process id, unique in its session.
        process: String,
        /// What it wrote so far. A later read starts after this.
        output: Output,
    },
    /// The backend ended it at its hard limit.
    TimedOut {
        /// What it wrote.
        output: Output,
    },
    /// A stop request ended it ([`ExecBackend::cancel`]).
    Stopped {
        /// What it wrote.
        output: Output,
    },
}

/// What a read of a process finds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// The output since the last read, or since the command's own result.
    pub output: Output,
    /// Whether it has ended. A read that reports the end is the last: the
    /// backend then forgets the process.
    pub ended: Option<Ended>,
}

/// How a process ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// The exit code; `None` when a signal ended it.
    pub code: Option<i32>,
}

/// A process a session has, as [`ExecBackend::processes`] lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    /// Its id, unique in its session.
    pub id: String,
    /// The linked folder it started in, by id.
    pub folder: String,
    /// Its command line.
    pub command: String,
    /// Whether it is still running. An ended one stays listed until a
    /// read has reported its end.
    pub running: bool,
}

/// A backend failure, with one of [`harness_core::shell::errors`] or a
/// code of the backend's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecError {
    /// The error code.
    pub code: &'static str,
    /// What the model reads: one sentence that says what to do next.
    pub message: String,
}

impl ExecError {
    /// An error with a code and a message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The result of a backend call.
pub type ExecResult<T> = Result<T, ExecError>;

/// Where commands run. The host gives one per engine; [`ScriptedExec`] is
/// the fake, and [`contract`] is the suite every implementation passes.
///
/// A backend applies the [`Confinement`] of each command or does not run
/// it. It keeps at most [`harness_core::shell::PROCESS_MAX`] processes
/// running per session, never lets one session see another's, runs every
/// command with its input closed, and leaves no child behind: a command
/// ends with its whole process tree, and every process ends with the
/// engine.
pub trait ExecBackend: Send + Sync {
    /// What it is, for a result's meta: `host` or `cell`.
    fn name(&self) -> &'static str;

    /// Whether it enforces a [`Confinement`] exactly, so that a command
    /// can touch only what the person mounted for it. True only where the
    /// command runs apart from the person's machine.
    fn confined(&self) -> bool;
    /// How exactly it applies a confinement. [`confined`](Self::confined)
    /// must equal `enforcement() == Full`; the contract checks it.
    fn enforcement(&self) -> Enforcement {
        if self.confined() {
            Enforcement::Full
        } else {
            Enforcement::None
        }
    }
    /// What it kept the command of `call` from doing, as it saw it; asked
    /// once after the command's run or read.
    fn refused(&self, session: &SessionId, call: &CallId) -> Vec<refused::Refused> {
        let _ = (session, call);
        Vec::new()
    }

    /// The places no command may read or write, whatever is granted. The
    /// tools put them in every [`Confinement`].
    fn never(&self) -> Vec<String> {
        Vec::new()
    }

    /// Run a command and wait for it at most `wait_ms`. Refused with
    /// `shell.too_many` when the session's processes are all in use, and
    /// with `shell.unconfined` when the confinement cannot be applied; a
    /// refused command has not run.
    fn run<'a>(&'a self, command: &'a Command) -> BoxFuture<'a, ExecResult<Ran>>;

    /// The new output of a session's process, and whether it has ended.
    /// `shell.unknown_process` for an id the session does not have.
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
    ) -> BoxFuture<'a, ExecResult<Progress>>;

    /// End a session's process and its whole tree, and forget it. Gives
    /// the output since the last read.
    fn stop<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
    ) -> BoxFuture<'a, ExecResult<Output>>;

    /// A stop request for the command `call` is waiting on: end it and its
    /// whole tree now, so its [`ExecBackend::run`] ends with
    /// [`Ran::Stopped`]. From this request on it never becomes a process.
    /// A call with nothing in the foreground is left alone: a command
    /// that was a process before the request came stays one, also when
    /// its run has not given `Running` yet. Who asks for a stop therefore
    /// still takes the run's result, and stops by id a process it finds
    /// there.
    fn cancel(&self, session: &SessionId, call: &CallId);

    /// The session's processes, oldest first.
    fn processes(&self, session: &SessionId) -> Vec<Process>;

    /// These sessions are gone: end everything they have running, waiting
    /// commands included, and forget their processes.
    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()>;
}
