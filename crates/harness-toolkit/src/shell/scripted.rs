// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A scripted command backend: the fake the harness tests run on. Nothing
//! is executed. Each command line is given a [`Step`] that says what it
//! does; a command with none ends like one the shell could not find. It
//! keeps what it was asked, so a test can read the commands, the stop
//! requests and the confinement each command came with.

mod knobs;

use super::refused::Refused;
use super::{Command, Confinement, Ended, Enforcement, ExecBackend, ExecError, ExecResult};
use super::{Output, Process, Progress, Ran};
use harness_core::future::{ready, BoxFuture};
use harness_core::shell::{errors as code, PROCESS_MAX};
use harness_core::{CallId, SessionId};
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

/// What a scripted command does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Ends within its wait.
    Exit {
        /// The exit code.
        code: i32,
        /// What it wrote.
        output: String,
    },
    /// Still running at the deadline. Each later read finds the next of
    /// `later`; with an `exit`, the read that finds the last also finds
    /// the end. Without one it runs until it is stopped.
    Stay {
        /// What it wrote before the deadline.
        first: String,
        /// What each later read finds, in order.
        later: Vec<String>,
        /// The exit code, if it ends by itself.
        exit: Option<i32>,
    },
    /// Runs past the backend's hard limit and is ended there.
    Timeout {
        /// What it wrote.
        output: String,
    },
    /// Waits in the foreground until it is stopped.
    Hang {
        /// What it wrote before the stop.
        output: String,
    },
    /// Waits in the foreground until its deadline passes, which a test
    /// says with [`ScriptedExec::deadline`]. From then it is a process,
    /// before its run has given `Running`; a stop request no longer ends
    /// it. A stop request before the deadline ends it.
    Late {
        /// What it wrote before the deadline.
        first: String,
    },
    /// The backend refuses or fails.
    Fail(ExecError),
}

struct Proc {
    id: String,
    folder: String,
    command: String,
    later: VecDeque<String>,
    exit: Option<i32>,
}

/// A command waiting in the foreground.
struct Waiting {
    stopped: bool,
    waker: Option<Waker>,
    /// The folder and command line of one that becomes a process at its
    /// deadline.
    late: Option<(String, String)>,
    /// The process it became, until its run hands the id over.
    process: Option<String>,
}

impl Waiting {
    fn stop(&mut self) {
        self.stopped = true;
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

#[derive(Default)]
struct State {
    script: BTreeMap<String, Step>,
    procs: BTreeMap<SessionId, Vec<Proc>>,
    minted: BTreeMap<SessionId, u32>,
    waiting: BTreeMap<(SessionId, CallId), Waiting>,
    ran: Vec<Command>,
    cancels: Vec<(SessionId, CallId)>,
    stops: Vec<(SessionId, String)>,
    unconfined: bool,
    limit: Option<usize>,
    knobs: knobs::Knobs,
}

/// The scripted backend.
pub struct ScriptedExec {
    state: Arc<Mutex<State>>,
    confined: bool,
    never: Vec<String>,
}

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn unknown(process: &str) -> ExecError {
    ExecError::new(
        code::UNKNOWN_PROCESS,
        format!("No process {process} is running in this chat."),
    )
}

impl ScriptedExec {
    /// A backend that stands for the person's own machine: not confined.
    pub fn host() -> Self {
        Self {
            state: Arc::default(),
            confined: false,
            never: vec!["engine".into()],
        }
    }

    /// A backend that enforces every confinement exactly.
    pub fn cell() -> Self {
        Self {
            confined: true,
            ..Self::host()
        }
    }

    /// Say what `command` does.
    pub fn on(&self, command: &str, step: Step) -> &Self {
        lock(&self.state).script.insert(command.into(), step);
        self
    }

    /// From now on no confinement can be applied (or it can again).
    pub fn unconfined(&self, broken: bool) {
        lock(&self.state).unconfined = broken;
    }

    /// Change the most processes a session may have. Only for a test that
    /// shows the contract catches a backend without the limit.
    pub fn limit(&self, most: usize) {
        lock(&self.state).limit = Some(most);
    }

    /// Every command that was run, in order, as the backend received it.
    pub fn ran(&self) -> Vec<Command> {
        lock(&self.state).ran.clone()
    }

    /// The confinement of the last command that was run.
    pub fn last_confinement(&self) -> Option<Confinement> {
        lock(&self.state).ran.last().map(|c| c.confinement.clone())
    }

    /// Every call a stop was requested for, each once, in order.
    pub fn cancels(&self) -> Vec<(SessionId, CallId)> {
        lock(&self.state).cancels.clone()
    }

    /// Every process stopped by id, in order.
    pub fn stops(&self) -> Vec<(SessionId, String)> {
        lock(&self.state).stops.clone()
    }

    /// How many commands are alive over all sessions: the processes and
    /// the commands waiting in the foreground.
    pub fn alive(&self) -> usize {
        let st = lock(&self.state);
        let waiting = st.waiting.values().filter(|w| w.process.is_none());
        st.procs.values().map(Vec::len).sum::<usize>() + waiting.count()
    }

    /// The deadline of the command `call` is waiting on passes: a
    /// [`Step::Late`] command becomes a process there and then. False when
    /// the call has no such command waiting.
    pub fn deadline(&self, session: &SessionId, call: &CallId) -> bool {
        let mut st = lock(&self.state);
        let key = (session.clone(), call.clone());
        let late = match st.waiting.get(&key) {
            Some(w) if !w.stopped && w.process.is_none() => w.late.clone(),
            _ => None,
        };
        let Some((folder, command)) = late else {
            return false;
        };
        let id = st.mint(session);
        st.procs.entry(session.clone()).or_default().push(Proc {
            id: id.clone(),
            folder,
            command,
            later: VecDeque::new(),
            exit: None,
        });
        if let Some(w) = st.waiting.get_mut(&key) {
            w.process = Some(id);
            if let Some(waker) = w.waker.take() {
                waker.wake();
            }
        }
        true
    }
}

impl State {
    /// The next process id of a session.
    fn mint(&mut self, session: &SessionId) -> String {
        let n = self.minted.entry(session.clone()).or_default();
        *n += 1;
        format!("p{n}")
    }
}

/// A foreground wait that ends with a stop, or at its deadline for a
/// command that becomes a process there. Dropped while it waits, it is
/// gone: a run that is given up leaves nothing in the foreground. What
/// had become a process stays one.
struct Hung {
    state: Arc<Mutex<State>>,
    key: (SessionId, CallId),
    output: String,
}

impl Future for Hung {
    type Output = ExecResult<Ran>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut st = lock(&self.state);
        let became = st.waiting.get_mut(&self.key).and_then(|w| w.process.take());
        if let Some(process) = became {
            st.waiting.remove(&self.key);
            return Poll::Ready(Ok(Ran::Running {
                process,
                output: Output::of(self.output.clone()),
            }));
        }
        match st.waiting.get_mut(&self.key) {
            Some(w) if !w.stopped => {
                w.waker = Some(cx.waker().clone());
                Poll::Pending
            }
            _ => {
                st.waiting.remove(&self.key);
                Poll::Ready(Ok(Ran::Stopped {
                    output: Output::of(self.output.clone()),
                }))
            }
        }
    }
}

impl Drop for Hung {
    fn drop(&mut self) {
        lock(&self.state).waiting.remove(&self.key);
    }
}

impl ExecBackend for ScriptedExec {
    fn name(&self) -> &'static str {
        if self.confined {
            "cell"
        } else {
            "host"
        }
    }

    fn confined(&self) -> bool {
        self.confined
    }

    fn never(&self) -> Vec<String> {
        self.never.clone()
    }

    fn enforcement(&self) -> Enforcement {
        let set = lock(&self.state).knobs.enforcement;
        set.unwrap_or(if self.confined {
            Enforcement::Full
        } else {
            Enforcement::None
        })
    }

    fn refused(&self, session: &SessionId, call: &CallId) -> Vec<Refused> {
        lock(&self.state).knobs.take(session, call)
    }

    fn run<'a>(&'a self, command: &'a Command) -> BoxFuture<'a, ExecResult<Ran>> {
        let mut st = lock(&self.state);
        if st.unconfined {
            return ready(Err(ExecError::new(
                code::UNCONFINED,
                "The command did not run: it could not be confined on this computer.",
            )));
        }
        if st.knobs.runner_fails {
            return ready(Err(ExecError::new(code::UNCONFINED, super::RUNNER_FAILED)));
        }
        let running = st.procs.get(&command.session).map_or(0, Vec::len);
        if running >= st.limit.unwrap_or(PROCESS_MAX) {
            return ready(Err(ExecError::new(
                code::TOO_MANY,
                format!(
                    "{PROCESS_MAX} processes are already running in this chat. Stop one with process_stop first."
                ),
            )));
        }
        st.ran.push(command.clone());
        st.knobs.ran(&command.session, &command.call);
        let mut step = st.script.get(&command.command).cloned();
        if step.is_none() && command.command == "env" {
            let output = st.knobs.env();
            step = Some(Step::Exit { code: 0, output });
        }
        let step = step.unwrap_or_else(|| {
            let name = command.command.split_whitespace().next().unwrap_or("");
            Step::Exit {
                code: 127,
                output: format!("sh: {name}: command not found\n"),
            }
        });
        let late = matches!(step, Step::Late { .. });
        match step {
            Step::Exit { code, output } => ready(Ok(Ran::Exited {
                code: Some(code),
                output: Output::of(output),
            })),
            Step::Timeout { output } => ready(Ok(Ran::TimedOut {
                output: Output::of(output),
            })),
            Step::Fail(e) => ready(Err(e)),
            Step::Stay { first, later, exit } => {
                let id = st.mint(&command.session);
                st.procs
                    .entry(command.session.clone())
                    .or_default()
                    .push(Proc {
                        id: id.clone(),
                        folder: command.folder.clone(),
                        command: command.command.clone(),
                        later: later.into(),
                        exit,
                    });
                ready(Ok(Ran::Running {
                    process: id,
                    output: Output::of(first),
                }))
            }
            Step::Hang { output } | Step::Late { first: output } => {
                let key = (command.session.clone(), command.call.clone());
                let waiting = Waiting {
                    stopped: false,
                    waker: None,
                    late: late.then(|| (command.folder.clone(), command.command.clone())),
                    process: None,
                };
                st.waiting.insert(key.clone(), waiting);
                Box::pin(Hung {
                    state: self.state.clone(),
                    key,
                    output,
                })
            }
        }
    }

    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
    ) -> BoxFuture<'a, ExecResult<Progress>> {
        let mut st = lock(&self.state);
        let procs = st.procs.entry(session.clone()).or_default();
        let Some(i) = procs.iter().position(|p| p.id == process) else {
            return ready(Err(unknown(process)));
        };
        let text = procs[i].later.pop_front().unwrap_or_default();
        let ended = match procs[i].exit {
            Some(code) if procs[i].later.is_empty() => Some(Ended { code: Some(code) }),
            _ => None,
        };
        if ended.is_some() {
            procs.remove(i);
        }
        ready(Ok(Progress {
            output: Output::of(text),
            ended,
        }))
    }

    fn stop<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
    ) -> BoxFuture<'a, ExecResult<Output>> {
        let mut st = lock(&self.state);
        let procs = st.procs.entry(session.clone()).or_default();
        let Some(i) = procs.iter().position(|p| p.id == process) else {
            return ready(Err(unknown(process)));
        };
        let mut gone = procs.remove(i);
        st.stops.push((session.clone(), process.to_owned()));
        // What it had written and nobody had read yet.
        let text = gone.later.pop_front().unwrap_or_default();
        ready(Ok(Output::of(text)))
    }

    fn cancel(&self, session: &SessionId, call: &CallId) {
        let mut st = lock(&self.state);
        let key = (session.clone(), call.clone());
        if !st.cancels.contains(&key) {
            st.cancels.push(key.clone());
        }
        // One that is a process by now is no longer in the foreground.
        if let Some(w) = st.waiting.get_mut(&key) {
            if w.process.is_none() {
                w.stop();
            }
        }
    }

    fn processes(&self, session: &SessionId) -> Vec<Process> {
        let st = lock(&self.state);
        let procs = st.procs.get(session).map(Vec::as_slice).unwrap_or(&[]);
        procs
            .iter()
            .map(|p| Process {
                id: p.id.clone(),
                folder: p.folder.clone(),
                command: p.command.clone(),
                running: true,
            })
            .collect()
    }

    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        let mut st = lock(&self.state);
        st.procs.retain(|s, _| !sessions.contains(s));
        for ((s, _), w) in st.waiting.iter_mut() {
            if sessions.contains(s) {
                w.process = None;
                w.stop();
            }
        }
        ready(())
    }
}
