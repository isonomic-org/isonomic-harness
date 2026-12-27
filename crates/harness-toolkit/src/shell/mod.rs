// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell kit (`docs/kits.md`): the backend the four tools run
//! commands through, and what they hand it. A command starts in a linked
//! folder, runs with its input closed or on a terminal of its own, and
//! either ends within its wait or stays on as a process the session reads,
//! writes to and stops.

pub mod clean;
pub mod contract;
pub mod danger;
pub mod env;
pub mod floor;
pub mod hidden;
pub mod keys;
mod kit;
pub mod limits;
pub mod live;
mod lost;
pub mod prompt;
pub mod refused;
mod scripted;
mod text;
mod tools;
mod types;

pub use kit::{ShellKit, ShellKitBuilder};
pub use lost::{open_processes, stopped_by_person};
pub use scripted::{ScriptedExec, Step};
pub use text::{fit, fit_with, fits, shorten_lines, Cut};
#[allow(deprecated)]
pub use tools::shell_kit;
pub use tools::{read_wait, wait_seconds, ShellTool, DEFAULT_CAP, MIN_CAP};
pub use types::*;

use harness_core::future::BoxFuture;
use harness_core::shell::errors;
use harness_core::{CallId, SessionId};
use std::sync::Arc;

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

/// The confinement of a command that may write `writable` (folder ids):
/// the backend's own places, each writable folder's protected places
/// ([`crate::files::protect::never_for`]), and for a backend that confines
/// exactly the home folder's secrets; and, read-only, each writable
/// folder's repository hooks and settings
/// ([`crate::files::protect::read_only_for`]), in grant order.
pub fn confine(backend: &dyn ExecBackend, writable: Vec<String>, network: bool) -> Confinement {
    use crate::files::protect;
    let mut never = backend.never();
    never.extend(writable.iter().flat_map(|f| protect::never_for(f)));
    if backend.enforcement() == Enforcement::Full {
        never.extend(protect::home_secrets());
    }
    let read_only = writable.iter().flat_map(|f| protect::read_only_for(f));
    Confinement {
        read_only: read_only.collect(),
        writable,
        never,
        network,
    }
}

/// Where commands run. The host gives one per engine; [`ScriptedExec`] is
/// the fake, and [`contract`] is the suite every implementation passes.
///
/// A backend applies the [`Confinement`] of each command or does not run
/// it. It keeps at most [`harness_core::shell::PROCESS_MAX`] processes
/// running per session, never lets one session see another's, runs every
/// command with the input it asks for ([`Stdin`]), and leaves no child
/// behind: a command ends with its whole process tree, and every process
/// ends with the engine.
///
/// Every command runs as one script of [`shell`](Self::shell), not
/// interactive and without the person's start files. Its environment is
/// [`env::filter`] of the backend's own plus `Command.env`. A backend
/// keeps at most `OUTPUT_KEPT` bytes of a command's unread output and
/// counts older bytes in `Output.omitted`. A wait of 0 watches the command
/// for `START_WINDOW_MS`. Writes, reads and stops of one process run one
/// after another. The methods after [`end`](Self::end) have defaults, so
/// an engine that has not moved to them still compiles: it then offers
/// no input, no waits, no notices and no live output.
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

    /// The shell that runs commands: `sh`, `zsh`, `bash`.
    fn shell(&self) -> &'static str {
        "sh"
    }

    /// The system: `macOS`, `Linux`; empty when unknown.
    fn platform(&self) -> &'static str {
        ""
    }

    /// The limits it applies to every process.
    fn limits(&self) -> Limits {
        Limits::DEFAULT
    }

    /// A read that waits. The default reads once.
    fn read_within<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
        _wait: Wait,
    ) -> BoxFuture<'a, ExecResult<Progress>> {
        self.read(session, process)
    }

    /// Send input to a process. `shell.no_input` when it takes none,
    /// `shell.ended` when it has ended, `shell.unknown_process` otherwise.
    fn write<'a>(
        &'a self,
        _session: &'a SessionId,
        process: &'a str,
        _typed: &'a Typed,
        _by: Typist,
    ) -> BoxFuture<'a, ExecResult<()>> {
        let e = ExecError::new(errors::NO_INPUT, format!("{process} takes no input here."));
        harness_core::future::ready(Err(e))
    }

    /// The end of what a process wrote, at most `max_bytes`, raw. Moves no
    /// cursor. Empty for an unknown id.
    fn peek(&self, _session: &SessionId, _process: &str, _max_bytes: usize) -> String {
        String::new()
    }

    /// The end of what a process wrote, as [`peek`](Self::peek) gives it,
    /// for a look that is not activity: the silence clock is left as it
    /// was. A backend that cannot look without touching peeks.
    fn glance(&self, session: &SessionId, process: &str, max_bytes: usize) -> String {
        self.peek(session, process, max_bytes)
    }

    /// Processes that ended while no call was waiting on them, each once,
    /// in the order they ended. A process whose end a read, a stop or a
    /// write reported is never listed, nor one the person stopped.
    fn take_ended(&self) -> Vec<(SessionId, String, Ended)> {
        Vec::new()
    }

    /// Where live output goes; `None` stops it.
    fn watch(&self, _sink: Option<Arc<dyn LiveSink>>) {}

    /// The person sent a message: end every waiting read of the session
    /// now, with what there is.
    fn heard(&self, _session: &SessionId) {}
}
