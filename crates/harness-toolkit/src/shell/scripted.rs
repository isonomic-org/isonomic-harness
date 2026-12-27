// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A scripted command backend: the fake the harness tests run on. Nothing
//! is executed. Each command line is given a [`Step`] that says what it
//! does; a command with none ends like one the shell could not find. Time
//! is a clock of its own that nothing sleeps on: a test moves it with
//! [`ScriptedExec::advance`], and a waiting read moves it to the next
//! thing that happens unless the test holds it. It keeps what it was
//! asked, so a test can read the commands, the stop requests, the writes
//! and the confinement each command came with.

mod input;
mod knobs;
mod steps;

pub use steps::Step;

use super::refused::Refused;
use super::{Command, Confinement, Ended, Enforcement, ExecBackend, ExecError, ExecResult};
use super::{Limits, LiveSink, Output, Process, Progress, Ran, Stdin, Typed, Typist, Wait};
use harness_core::future::{ready, BoxFuture};
use harness_core::shell::{errors as code, OUTPUT_KEPT, PROCESS_MAX, START_WINDOW_MS};
use harness_core::{CallId, Millis, SessionId};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use steps::{ring, Kind, Proc};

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
    clock: Millis,
    /// Ends seen with no read waiting, counted for their order.
    ends: u64,
    /// What a read that waited on a stopped process gets.
    gone: BTreeMap<(SessionId, String), (Ended, Output)>,
    /// Waiting reads to wake when something changes.
    wakers: Vec<Waker>,
    /// Raised by `heard`, per session.
    heard: BTreeMap<SessionId, u64>,
    sink: Option<Arc<dyn LiveSink>>,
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

    /// How many commands are alive over all sessions: the running
    /// processes and the commands waiting in the foreground.
    pub fn alive(&self) -> usize {
        let st = lock(&self.state);
        let waiting = st.waiting.values().filter(|w| w.process.is_none());
        let procs = st.procs.values().flatten().filter(|p| p.running());
        procs.count() + waiting.count()
    }

    /// How many commands of one session are alive.
    pub fn alive_in(&self, session: &SessionId) -> usize {
        let st = lock(&self.state);
        let waiting = st.waiting.iter().filter(|((s, _), w)| s == session && w.process.is_none());
        let procs = st.procs.get(session).into_iter().flatten();
        procs.filter(|p| p.running()).count() + waiting.count()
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
        let now = st.clock;
        let p = Proc::new(id.clone(), &folder, &command, Kind::Still, now);
        st.procs.entry(session.clone()).or_default().push(p);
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

    fn proc(&mut self, session: &SessionId, id: &str) -> Option<&mut Proc> {
        let procs = self.procs.get_mut(session)?;
        procs.iter_mut().find(|p| p.id == id)
    }

    /// Everything due on every process up to the clock.
    fn settle(&mut self) {
        let (now, limits) = (self.clock, self.knobs.limits);
        let ends = &mut self.ends;
        for procs in self.procs.values_mut() {
            procs.retain_mut(|p| !p.settle(now, &limits, ends));
        }
    }

    /// What a process wrote as it started.
    fn first(&mut self, session: &SessionId, id: &str, text: &str) {
        let now = self.clock;
        if let Some(p) = self.proc(session, id) {
            p.wrote(now, text);
        }
    }

    fn wake(&mut self) {
        for w in self.wakers.drain(..) {
            w.wake();
        }
    }

    /// A new process for `command`, started now.
    fn start(&mut self, command: &Command, kind: Kind) -> String {
        let id = self.mint(&command.session);
        let mut p = Proc::new(id.clone(), &command.folder, &command.command, kind, self.clock);
        p.takes_input = command.input == Stdin::Terminal;
        p.terminal = p.takes_input && !self.knobs.no_terminal;
        self.procs.entry(command.session.clone()).or_default().push(p);
        id
    }

    /// The run's answer for a process just started: what it wrote within
    /// the window, or its end.
    fn started(&mut self, session: &SessionId, id: &str, window: Millis) -> Ran {
        if !self.knobs.hold {
            let until = self.clock + window;
            let limits = self.knobs.limits;
            let next = self.proc(session, id).and_then(|p| p.next(&limits));
            let to = match next {
                Some(t) if t < until => t,
                _ => until,
            };
            let waits = self.proc(session, id).is_some_and(|p| p.terminal);
            if !waits {
                self.clock = self.clock.max(to);
            }
            self.settle();
        }
        let (now, exact) = (self.clock, self.knobs.exact_waiting);
        let Some(p) = self.proc(session, id) else {
            return Ran::Exited {
                code: None,
                output: Output::default(),
            };
        };
        let output = p.take();
        let waiting = p.waiting(now, exact);
        let terminal = p.terminal;
        match p.ended.clone() {
            Some((_, e)) => {
                let procs = self.procs.entry(session.clone()).or_default();
                procs.retain(|p| p.id != id);
                Ran::Exited {
                    code: e.code,
                    output,
                }
            }
            _ => Ran::Running {
                process: id.to_owned(),
                output,
                terminal,
                waiting,
            },
        }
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
                terminal: false,
                waiting: false,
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

fn exited(code: i32, text: &str, omit: u64) -> Ran {
    let mut text = text.to_owned();
    let dropped = ring(&mut text, OUTPUT_KEPT);
    Ran::Exited {
        code: Some(code),
        output: Output {
            text,
            omitted: dropped + omit,
        },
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
        st.settle();
        let running = st.procs.get(&command.session);
        let running = running.map_or(0, |p| p.iter().filter(|p| p.running()).count());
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
        let omit = st.knobs.omitted(&command.command);
        let step = st.knobs.step_for(&st.script, command);
        let window = if command.wait_ms == 0 {
            START_WINDOW_MS
        } else {
            command.wait_ms
        };
        let closed = command.input == Stdin::Closed;
        let late = matches!(step, Step::Late { .. });
        let ran = match step {
            Step::Exit { code, output } => exited(code, &output, omit),
            Step::Timeout { output } => Ran::TimedOut {
                output: Output::of(output),
            },
            Step::Fail(e) => return ready(Err(e)),
            Step::Reads { exit } if closed => exited(exit, "", omit),
            Step::Prompt { first, .. } if closed => exited(1, &first, omit),
            Step::Stay { first, later, exit } => {
                let kind = Kind::Stay {
                    later: later.into(),
                    exit,
                };
                let id = st.start(command, kind);
                Ran::Running {
                    process: id,
                    output: Output::of(first),
                    terminal: command.input == Stdin::Terminal && !st.knobs.no_terminal,
                    waiting: false,
                }
            }
            Step::Timed { first, later, exit } => {
                let kind = Kind::Timed {
                    later: later.into(),
                    exit,
                };
                let id = st.start(command, kind);
                st.first(&command.session, &id, &first);
                st.started(&command.session, &id, window)
            }
            Step::Prompt {
                first,
                replies,
                exit,
            } => {
                let kind = Kind::Prompt {
                    replies: replies.into(),
                    exit,
                };
                let id = st.start(command, kind);
                st.first(&command.session, &id, &first);
                st.started(&command.session, &id, window)
            }
            Step::Reads { exit } => {
                let id = st.start(command, Kind::Reads { exit });
                st.started(&command.session, &id, window)
            }
            Step::Ended { code, output } => {
                let id = st.start(command, Kind::Still);
                let (now, mut n) = (st.clock, st.ends);
                if let Some(p) = st.proc(&command.session, &id) {
                    p.wrote(now, &output);
                    p.end(now, Ended::exit(code), &mut n);
                }
                st.ends = n;
                Ran::Running {
                    process: id,
                    output: Output::default(),
                    terminal: false,
                    waiting: false,
                }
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
                return Box::pin(Hung {
                    state: self.state.clone(),
                    key,
                    output,
                });
            }
        };
        ready(Ok(ran))
    }

    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
    ) -> BoxFuture<'a, ExecResult<Progress>> {
        ready(input::read_now(&mut lock(&self.state), session, process))
    }

    fn stop<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
    ) -> BoxFuture<'a, ExecResult<Output>> {
        ready(input::stop(&mut lock(&self.state), session, process))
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
        let mut st = lock(&self.state);
        st.settle();
        let (now, exact) = (st.clock, st.knobs.exact_waiting);
        let procs = st.procs.get(session).map(Vec::as_slice).unwrap_or(&[]);
        procs
            .iter()
            .map(|p| Process {
                id: p.id.clone(),
                folder: p.folder.clone(),
                command: p.command.clone(),
                running: p.running(),
                started: p.started,
                takes_input: p.takes_input && p.running(),
                terminal: p.terminal,
                waiting: p.waiting(now, exact),
                bytes: p.bytes,
            })
            .collect()
    }

    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        let mut st = lock(&self.state);
        st.procs.retain(|s, _| !sessions.contains(s));
        st.gone.retain(|(s, _), _| !sessions.contains(s));
        for ((s, _), w) in st.waiting.iter_mut() {
            if sessions.contains(s) {
                w.process = None;
                w.stop();
            }
        }
        st.wake();
        ready(())
    }

    fn shell(&self) -> &'static str {
        lock(&self.state).knobs.named.0
    }

    fn platform(&self) -> &'static str {
        lock(&self.state).knobs.named.1
    }

    fn limits(&self) -> Limits {
        lock(&self.state).knobs.limits
    }

    fn read_within<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
        wait: Wait,
    ) -> BoxFuture<'a, ExecResult<Progress>> {
        Box::pin(input::Within::new(self.state.clone(), session, process, wait))
    }

    fn write<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
        typed: &'a Typed,
        by: Typist,
    ) -> BoxFuture<'a, ExecResult<()>> {
        ready(input::write(&mut lock(&self.state), session, process, typed, by))
    }

    fn peek(&self, session: &SessionId, process: &str, max_bytes: usize) -> String {
        input::peek(&mut lock(&self.state), session, process, max_bytes)
    }

    fn take_ended(&self) -> Vec<(SessionId, String, Ended)> {
        input::take_ended(&mut lock(&self.state))
    }

    fn watch(&self, sink: Option<Arc<dyn LiveSink>>) {
        lock(&self.state).sink = sink;
    }

    fn heard(&self, session: &SessionId) {
        let mut st = lock(&self.state);
        *st.heard.entry(session.clone()).or_default() += 1;
        st.knobs.heards.push(session.clone());
        st.wake();
    }
}

impl ScriptedExec {
    /// The fake's clock now.
    pub fn now(&self) -> Millis {
        lock(&self.state).clock
    }

    /// Move the fake's clock: what is due happens, and waiting reads look
    /// again.
    pub fn advance(&self, ms: u64) {
        let mut st = lock(&self.state);
        st.clock += ms;
        st.settle();
        st.wake();
    }

    /// The `LiveSink` given by `watch`, to push output through in a test.
    pub fn sink(&self) -> Option<Arc<dyn LiveSink>> {
        lock(&self.state).sink.clone()
    }
}
