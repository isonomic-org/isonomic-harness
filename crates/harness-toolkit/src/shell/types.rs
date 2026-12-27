// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell tools hand an [`ExecBackend`](super::ExecBackend) and
//! what it hands back.

use harness_core::{AppId, CallId, Millis, SessionId};

/// What a command may reach, worked out from the app's grants and handed
/// to the backend with every command. A backend that cannot apply it runs
/// nothing (`shell.unconfined`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Confinement {
    /// The linked folders the command may write, by id.
    pub writable: Vec<String>,
    /// Places inside writable folders the command may read and not write
    /// or create, as `<folder id>/<relative path>`: they make code run
    /// later without an approval.
    pub read_only: Vec<String>,
    /// The places the command may neither read nor write, whatever is
    /// granted: the engine's own, as `ExecBackend::never` names them.
    pub never: Vec<String>,
    /// Whether the network is allowed.
    pub network: bool,
}

/// What a command's input is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stdin {
    /// Closed: a program that reads sees the end at once.
    #[default]
    Closed,
    /// A terminal of its own, for `process_write`.
    Terminal,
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
    /// running then stays on as a process; 0 watches it for
    /// `START_WINDOW_MS` only.
    pub wait_ms: u64,
    /// What it may reach.
    pub confinement: Confinement,
    /// Variables set on top of the backend's own list, in order.
    pub env: Vec<(String, String)>,
    /// Its input.
    pub input: Stdin,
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
        /// It has a terminal (false: a plain pipe, or no input).
        terminal: bool,
        /// It is seen waiting for input.
        waiting: bool,
    },
    /// The backend ended it at its hard limit.
    TimedOut {
        /// What it wrote.
        output: Output,
    },
    /// A stop request ended it (`ExecBackend::cancel`).
    Stopped {
        /// What it wrote.
        output: Output,
    },
}

/// What a read of a process finds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// The output since the last result that showed its output.
    pub output: Output,
    /// Whether it has ended. A read that reports the end is the last: the
    /// backend then forgets the process.
    pub ended: Option<Ended>,
    /// It is seen waiting for input.
    pub waiting: bool,
}

/// How a process ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// The exit code; `None` when a signal or a limit ended it.
    pub code: Option<i32>,
    /// Why: exit, signal, life, silence or person.
    pub reason: harness_core::process::EndReason,
}

impl Ended {
    /// It exited with `code`.
    pub fn exit(code: i32) -> Self {
        Self {
            code: Some(code),
            reason: harness_core::process::EndReason::Exit,
        }
    }

    /// A signal ended it.
    pub fn signal() -> Self {
        Self {
            code: None,
            reason: harness_core::process::EndReason::Signal,
        }
    }
}

/// A process a session has, as `ExecBackend::processes` lists it.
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
    /// When it started.
    pub started: Millis,
    /// It was started with input and can be written to.
    pub takes_input: bool,
    /// It has a terminal.
    pub terminal: bool,
    /// It is seen waiting for input.
    pub waiting: bool,
    /// Bytes it wrote so far.
    pub bytes: u64,
}

/// The time limits of processes, in seconds. 0 means no limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// A process is ended this long after it started.
    pub life_s: u64,
    /// A process is ended after this long without output, a read or a
    /// write.
    pub silence_s: u64,
    /// An ended process nobody read is forgotten after this long.
    pub kept_s: u64,
}

impl Limits {
    /// 3,600 s of life, 900 s of silence, 1,800 s kept after the end.
    pub const DEFAULT: Limits = Limits {
        life_s: harness_core::shell::LIFE_S,
        silence_s: harness_core::shell::SILENCE_S,
        kept_s: harness_core::shell::KEPT_S,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How long a read waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Return at the first new output plus `BURST_MS`, at the end, when
    /// the process waits for input, or after this many milliseconds.
    First(u64),
    /// Return at the end, when the process waits for input, after
    /// `quiet_ms` without output once some arrived, or after `max_ms`.
    Settled {
        /// Quiet time after output, in milliseconds.
        quiet_ms: u64,
        /// The longest wait, in milliseconds.
        max_ms: u64,
    },
}

/// What is sent to a process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// These bytes, as they are.
    Bytes(Vec<u8>),
    /// The interrupt key: byte 0x03 on a terminal, the interrupt signal
    /// to the process group on a pipe.
    Interrupt,
    /// End of input: the end-of-file character on a terminal (twice when
    /// a line is partly typed), closing the pipe otherwise.
    EndOfInput,
}

/// Who sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typist {
    /// The model, through `process_write`.
    Model,
    /// The person. The echo of the line is not kept.
    Person,
}

/// Why a process id the model names is not there any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// The app restarted while it ran.
    Restart,
    /// The person stopped it.
    Person,
    /// It ended and was forgotten after the kept time.
    Expired,
}

/// Receives the output of commands as it comes, for the person's view.
pub trait LiveSink: Send + Sync {
    /// Raw output of a command or process, in order. `call` is the call
    /// waiting on it; a backend that does not know it (a read or a write
    /// of a process) passes an empty id, and the shell kit fills it in.
    fn output(&self, session: &SessionId, call: &CallId, process: Option<&str>, text: &str);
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
