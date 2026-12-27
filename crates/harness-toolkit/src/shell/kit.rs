// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`ShellKit`]: the four shell tools over one backend, and what the host
//! needs around them: the shell line, the processes a restart lost, the
//! ones the person stopped, the person's message ending waiting reads,
//! stop requests and the end of sessions.

use super::clean::Cleaner;
use super::tools::{Kept, ShellTool};
use super::{open_processes, stopped_by_person, ExecBackend, Gone, LiveSink};
use crate::Grants;
use harness_core::future::BoxFuture;
use harness_core::shell::{shell_line, SHELL_SPECS};
use harness_core::*;
use harness_tools::{Kit, ResultStore, Tool};
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

/// What the kit knows of one session's processes.
#[derive(Default)]
pub(super) struct Session {
    /// One cleaner per process.
    pub(super) cleaners: BTreeMap<String, Cleaner>,
    /// Ids a restart lost, and whether a result has said so.
    pub(super) lost: Vec<String>,
    pub(super) lost_said: bool,
    /// Ids the person stopped.
    pub(super) stopped: Vec<String>,
    /// Ids whose end a result reported.
    pub(super) finished: BTreeSet<String>,
    /// Ids started with input.
    pub(super) with_input: BTreeSet<String>,
    /// The highest process number seen.
    pub(super) highest: u64,
    /// The limits were said in a result.
    pub(super) limits_said: bool,
    /// Ids whose last read had no wait and found nothing.
    pub(super) quiet: BTreeSet<String>,
    /// The call waiting on each process, for live output.
    pub(super) waits: BTreeMap<String, CallId>,
}

/// What the four tools share.
pub(super) struct Shared {
    pub(super) backend: Arc<dyn ExecBackend>,
    pub(super) grants: Arc<dyn Grants>,
    pub(super) results: Option<Arc<dyn ResultStore>>,
    pub(super) skills: Option<String>,
    pub(super) calls: Mutex<VecDeque<Kept>>,
    pub(super) sessions: Mutex<BTreeMap<SessionId, Session>>,
}

fn number(id: &str) -> u64 {
    id.strip_prefix('p')
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

impl Shared {
    /// The kit's state of one session.
    pub(super) fn session<T>(&self, session: &SessionId, f: impl FnOnce(&mut Session) -> T) -> T {
        let mut all = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(session.clone()).or_default())
    }

    /// A process id was seen in a result.
    pub(super) fn seen(&self, session: &SessionId, id: &str) {
        self.session(session, |s| s.highest = s.highest.max(number(id)));
    }

    /// Why an id the session does not have is gone, if the kit knows.
    pub(super) fn gone(&self, session: &SessionId, id: &str) -> Option<Gone> {
        self.session(session, |s| {
            if s.stopped.iter().any(|p| p == id) {
                Some(Gone::Person)
            } else if s.lost.iter().any(|p| p == id) {
                Some(Gone::Restart)
            } else if s.finished.contains(id) || number(id) == 0 || number(id) > s.highest {
                None
            } else {
                Some(Gone::Expired)
            }
        })
    }

    fn drop_sessions(&self, sessions: &[SessionId]) {
        let mut all = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|s, _| !sessions.contains(s));
        drop(all);
        self.kept().retain(|k| !sessions.contains(&k.key.0));
    }

    pub(super) fn kept(&self) -> MutexGuard<'_, VecDeque<Kept>> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The shell kit: the four tools over one backend, and what the host
/// needs around them.
pub struct ShellKit {
    shared: Arc<Shared>,
    tools: Vec<Arc<ShellTool>>,
}

/// Builds a [`ShellKit`] with a result store and the skills' place.
pub struct ShellKitBuilder {
    backend: Arc<dyn ExecBackend>,
    grants: Arc<dyn Grants>,
    results: Option<Arc<dyn ResultStore>>,
    skills: Option<String>,
}

impl ShellKitBuilder {
    /// Keep cut output here, for `result_read`.
    pub fn results(mut self, store: Arc<dyn ResultStore>) -> Self {
        self.results = Some(store);
        self
    }

    /// The read-only place of the skills, for `ISONOMIC_SKILLS`.
    pub fn skills(mut self, place: Option<String>) -> Self {
        self.skills = place;
        self
    }

    /// Finish building.
    pub fn build(self) -> Arc<ShellKit> {
        let shared = Arc::new(Shared {
            backend: self.backend,
            grants: self.grants,
            results: self.results,
            skills: self.skills,
            calls: Mutex::new(VecDeque::new()),
            sessions: Mutex::new(BTreeMap::new()),
        });
        let tools = SHELL_SPECS
            .iter()
            .map(|spec| ShellTool::new(spec, shared.clone()))
            .collect();
        Arc::new(ShellKit { shared, tools })
    }
}

/// Fills in the call a backend does not know for a process's output.
struct Calls {
    sink: Arc<dyn LiveSink>,
    shared: Arc<Shared>,
}

impl LiveSink for Calls {
    fn output(&self, session: &SessionId, call: &CallId, process: Option<&str>, text: &str) {
        let waiting = match process {
            Some(p) if call.as_str().is_empty() => {
                self.shared.session(session, |s| s.waits.get(p).cloned())
            }
            _ => Some(call.clone()),
        };
        if let Some(call) = waiting {
            self.sink.output(session, &call, process, text);
        }
    }
}

impl ShellKit {
    /// The kit over `backend`, with no result store. `grants` says which
    /// folders a command may start in and write, and whether it may use
    /// the network.
    pub fn new(backend: Arc<dyn ExecBackend>, grants: Arc<dyn Grants>) -> Arc<Self> {
        Self::builder(backend, grants).build()
    }

    /// A kit to build with a result store and the skills' place.
    pub fn builder(backend: Arc<dyn ExecBackend>, grants: Arc<dyn Grants>) -> ShellKitBuilder {
        ShellKitBuilder {
            backend,
            grants,
            results: None,
            skills: None,
        }
    }

    /// The four tools, in the order of `SHELL_SPECS`.
    pub fn shell_tools(&self) -> Vec<Arc<ShellTool>> {
        self.tools.clone()
    }

    /// The backend, for the host's process calls.
    pub fn backend(&self) -> &Arc<dyn ExecBackend> {
        &self.shared.backend
    }

    /// The line for the system text of a session that is offered
    /// `run_command`.
    pub fn shell_line(&self) -> String {
        let b = &self.shared.backend;
        shell_line(b.shell(), b.platform())
    }

    /// Note the processes a loaded log left open, which a restart ended,
    /// and those the person stopped.
    pub fn loaded(&self, session: &SessionId, log: &[SessionEvent]) {
        let stopped = stopped_by_person(log);
        let mut lost = open_processes(log);
        lost.retain(|p| !stopped.contains(p));
        let highest = log.iter().filter_map(|e| match &e.event {
            Event::ToolResult(r) => r.meta.as_ref()?.get("process")?.as_str().map(number),
            _ => None,
        });
        let highest = highest.max().unwrap_or(0);
        self.shared.session(session, |s| {
            s.lost_said = lost.is_empty();
            s.lost = lost;
            s.stopped = stopped;
            s.highest = s.highest.max(highest);
        });
    }

    /// The person stopped a process now.
    pub fn stopped(&self, session: &SessionId, process: &str) {
        self.shared.session(session, |s| {
            if !s.stopped.iter().any(|p| p == process) {
                s.stopped.push(process.to_owned());
            }
            s.cleaners.remove(process);
        });
    }

    /// Why an id is gone, if the kit knows.
    pub fn gone(&self, session: &SessionId, process: &str) -> Option<Gone> {
        self.shared.gone(session, process)
    }

    /// The person sent a message: end waiting reads.
    pub fn heard(&self, session: &SessionId) {
        self.shared.backend.heard(session);
    }

    /// A stop request for a call.
    pub fn cancel(&self, session: &SessionId, call: &CallId) {
        if let Some(t) = self.tools.first() {
            t.cancel(session, call);
        }
    }

    /// These sessions are gone: their processes end and the kit forgets
    /// them.
    pub fn close<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.shared.backend.end(sessions).await;
            self.shared.drop_sessions(sessions);
        })
    }

    /// Where live output goes, with the call filled in for processes;
    /// `None` stops it.
    pub fn watch(&self, sink: Option<Arc<dyn LiveSink>>) {
        let shared = self.shared.clone();
        let wrapped = sink.map(|sink| Arc::new(Calls { sink, shared }) as Arc<dyn LiveSink>);
        self.shared.backend.watch(wrapped);
    }
}

impl Kit for ShellKit {
    fn name(&self) -> &'static str {
        "shell"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.tools.iter().map(ShellTool::tool).collect()
    }

    /// A loaded session's log says which processes a restart ended.
    fn open(&self, session: &SessionId, from: Option<&SessionId>, log: &[SessionEvent]) {
        if from.is_none() {
            self.loaded(session, log);
        }
    }

    /// The command the call waits on is asked to stop.
    fn stop(&self, session: &SessionId, call: &CallId) {
        self.cancel(session, call);
    }

    /// A shell call ends its command, or the process the command became,
    /// before it ends.
    fn stops_calls(&self) -> bool {
        true
    }

    /// No command or process of theirs is left running.
    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.shared.backend.end(sessions)
    }

    /// Their commands and processes have ended already: nothing is kept.
    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        harness_core::future::ready(Ok(()))
    }

    fn drop_sessions(&self, sessions: &[SessionId]) {
        self.shared.drop_sessions(sessions);
    }

    /// The person's message ends the session's waiting reads.
    fn heard(&self, session: &SessionId, _content: &[Block]) {
        ShellKit::heard(self, session);
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
