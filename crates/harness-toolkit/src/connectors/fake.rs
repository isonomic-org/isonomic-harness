// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`ScriptedConnections`]: a [`Connections`] service for tests, whose
//! connections, states, answers, questions and hangs a test arranges, and
//! which records what it was asked.

use crate::services::{ConnCall, ConnState, Connection, Connections, Operation, ServiceError};
use harness_core::fault::{Fault, FaultPlan};
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::connectors::connection_errors as code;
use harness_core::*;
use harness_tools::{AskForm, AskReply};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

type Key = (String, String);

/// A hanging call: it ends when it is cancelled.
#[derive(Default)]
struct Hold {
    cancelled: bool,
    waker: Option<Waker>,
}

struct Hung(Arc<Mutex<Hold>>);

impl Future for Hung {
    type Output = Result<Value, ServiceError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut h = lock(&self.0);
        if h.cancelled {
            return Poll::Ready(Err(ServiceError::new("connection.cancelled", "Cancelled.")));
        }
        h.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

#[derive(Default)]
struct State {
    owners: BTreeMap<AppId, Vec<(Connection, Vec<Operation>)>>,
    answers: BTreeMap<Key, Result<Value, ServiceError>>,
    asks: BTreeMap<Key, AskForm>,
    hangs: Vec<Key>,
    deadlines: BTreeMap<String, u64>,
    held: BTreeMap<CallId, Arc<Mutex<Hold>>>,
    lists: usize,
    fetches: usize,
    calls: Vec<ConnCall>,
    cancels: Vec<(SessionId, CallId)>,
    revision: u64,
}

impl State {
    fn find(&mut self, handle: &str) -> Option<&mut (Connection, Vec<Operation>)> {
        self.owners
            .values_mut()
            .flatten()
            .find(|(c, _)| c.handle == handle)
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A connection service a test scripts. Unscripted calls echo
/// `{operation, input}`.
#[derive(Default)]
pub struct ScriptedConnections {
    state: Mutex<State>,
    /// Faults by operation: `list`, `operations`, `call`.
    pub plan: Arc<FaultPlan>,
}

impl ScriptedConnections {
    /// No connections.
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Give `owner` a connection and its operations.
    pub fn add(&self, owner: &str, conn: Connection, ops: Vec<Operation>) {
        let mut s = lock(&self.state);
        s.owners
            .entry(AppId::from(owner))
            .or_default()
            .push((conn, ops));
        s.revision += 1;
    }

    /// Set a connection's state.
    pub fn set_state(&self, handle: &str, state: ConnState) {
        if let Some((c, _)) = lock(&self.state).find(handle) {
            c.state = state;
        }
    }

    /// Set whether the engine vouches for a connection.
    pub fn set_verified(&self, handle: &str, verified: bool) {
        if let Some((c, _)) = lock(&self.state).find(handle) {
            c.verified = verified;
        }
    }

    /// Withdraw an operation: it is no longer listed, and a call of it
    /// answers `connection.gone`.
    pub fn withdraw(&self, handle: &str, operation: &str) {
        let mut s = lock(&self.state);
        if let Some((c, ops)) = s.find(handle) {
            ops.retain(|o| o.name != operation);
            c.operations.retain(|o| o != operation);
        }
        s.revision += 1;
    }

    /// An engine-set deadline for a connection.
    pub fn set_deadline(&self, handle: &str, ms: u64) {
        lock(&self.state).deadlines.insert(handle.into(), ms);
    }

    /// What a call of `operation` answers. In a text answer, `{name}`
    /// stands for the accepted value of the question field `name`.
    pub fn answer(&self, handle: &str, operation: &str, answer: Result<Value, ServiceError>) {
        let key = (handle.to_owned(), operation.to_owned());
        lock(&self.state).answers.insert(key, answer);
    }

    /// A call of `operation` asks the person `form` first.
    pub fn ask_first(&self, handle: &str, operation: &str, form: AskForm) {
        let key = (handle.to_owned(), operation.to_owned());
        lock(&self.state).asks.insert(key, form);
    }

    /// A call of `operation` never ends until it is cancelled.
    pub fn hang(&self, handle: &str, operation: &str) {
        let key = (handle.to_owned(), operation.to_owned());
        lock(&self.state).hangs.push(key);
    }

    /// How many times connections were listed.
    pub fn lists(&self) -> usize {
        lock(&self.state).lists
    }

    /// How many times operations were fetched.
    pub fn operation_fetches(&self) -> usize {
        lock(&self.state).fetches
    }

    /// The calls sent, each without its asker.
    pub fn calls(&self) -> Vec<ConnCall> {
        lock(&self.state).calls.clone()
    }

    /// The cancels received.
    pub fn cancels(&self) -> Vec<(SessionId, CallId)> {
        lock(&self.state).cancels.clone()
    }

    fn faulted(&self, op: &str) -> Option<Fault> {
        match self.plan.next(op) {
            Some(Fault::Panic) => panic!("fault plan: {op}"),
            other => other,
        }
    }

    /// What a call answers before asking anything: the state's refusal,
    /// a withdrawn operation, a hang, or `None` to go on.
    fn before(&self, c: &ConnCall) -> Option<BoxFuture<'_, Result<Value, ServiceError>>> {
        let mut s = lock(&self.state);
        let mut sent = c.clone();
        sent.asker = None;
        s.calls.push(sent);
        let Some((conn, _)) = s.find(&c.handle) else {
            let msg = "That connection does not allow this.";
            return Some(ready(Err(ServiceError::new(code::DENIED, msg))));
        };
        let refused = match conn.state {
            ConnState::Ready => None,
            ConnState::NeedsSignIn => Some(ServiceError::new(code::NEEDS_AUTH, "Sign in.")),
            ConnState::Offline => Some(ServiceError::new(code::OFFLINE, "Unreachable.")),
        };
        if !conn.operations.iter().any(|o| o == &c.operation) && refused.is_none() {
            return Some(ready(Err(ServiceError::new(code::GONE, "Withdrawn."))));
        }
        if let Some(e) = refused {
            return Some(ready(Err(e)));
        }
        let key = (c.handle.clone(), c.operation.clone());
        if s.hangs.contains(&key) {
            let hold = Arc::new(Mutex::new(Hold::default()));
            s.held.insert(c.call.clone(), hold.clone());
            return Some(Box::pin(Hung(hold)));
        }
        None
    }
}

/// `text` with each `{name}` made the accepted value of `name`.
fn filled(text: &str, values: &[(String, Value)]) -> String {
    let mut out = text.to_owned();
    for (name, v) in values {
        let shown = match v {
            Value::String(s) => s.clone(),
            other => serde_json::to_string(other).unwrap_or_default(),
        };
        out = out.replace(&format!("{{{name}}}"), &shown);
    }
    out
}

impl Connections for ScriptedConnections {
    fn list(&self, owner: &AppId) -> BoxFuture<'_, Vec<Connection>> {
        let mut s = lock(&self.state);
        s.lists += 1;
        let conns = s
            .owners
            .get(owner)
            .map(|cs| cs.iter().map(|(c, _)| c.clone()).collect());
        drop(s);
        match self.faulted("list") {
            Some(Fault::Hang) => harness_core::fault::never(),
            Some(_) => ready(Vec::new()),
            None => ready(conns.unwrap_or_default()),
        }
    }

    fn offered(&self, owner: &AppId) -> bool {
        lock(&self.state)
            .owners
            .get(owner)
            .is_some_and(|c| !c.is_empty())
    }

    fn operations(&self, owner: &AppId, handle: &str) -> BoxFuture<'_, Vec<Operation>> {
        let mut s = lock(&self.state);
        s.fetches += 1;
        let ops = s
            .owners
            .get(owner)
            .and_then(|cs| cs.iter().find(|(c, _)| c.handle == handle))
            .map(|(_, ops)| ops.clone());
        drop(s);
        match self.faulted("operations") {
            Some(Fault::Hang) => harness_core::fault::never(),
            Some(_) => ready(Vec::new()),
            None => ready(ops.unwrap_or_default()),
        }
    }

    fn call(
        &self,
        owner: &AppId,
        handle: &str,
        operation: &str,
        input: Value,
    ) -> BoxFuture<'_, Result<Value, ServiceError>> {
        self.call_with(ConnCall {
            owner: owner.clone(),
            session: SessionId::new("ses_direct"),
            call: CallId::new("cal_direct"),
            handle: handle.into(),
            operation: operation.into(),
            input,
            deadline_ms: 0,
            asker: None,
        })
    }

    fn call_with(&self, c: ConnCall) -> BoxFuture<'_, Result<Value, ServiceError>> {
        match self.faulted("call") {
            Some(Fault::Hang) => return harness_core::fault::never(),
            Some(_) => {
                return ready(Err(ServiceError::new(
                    "connection.failed",
                    "fault plan: call",
                )))
            }
            _ => {}
        }
        if let Some(early) = self.before(&c) {
            return early;
        }
        let key = (c.handle.clone(), c.operation.clone());
        let (form, answer) = {
            let s = lock(&self.state);
            (s.asks.get(&key).cloned(), s.answers.get(&key).cloned())
        };
        Box::pin(async move {
            let mut values = Vec::new();
            if let Some(form) = form {
                let reply = match &c.asker {
                    Some(a) => a.ask(form).await,
                    None => AskReply::Decline,
                };
                match reply {
                    AskReply::Accept(v) => values = v,
                    _ => {
                        let msg = "The person did not answer.";
                        return Err(ServiceError::new(code::DECLINED, msg));
                    }
                }
            }
            match answer {
                Some(Ok(Value::String(t))) => Ok(Value::String(filled(&t, &values))),
                Some(other) => other,
                None => Ok(Value::object([
                    ("operation", Value::from(c.operation.as_str())),
                    ("input", c.input),
                ])),
            }
        })
    }

    fn cancel(&self, session: &SessionId, call: &CallId) {
        let mut s = lock(&self.state);
        s.cancels.push((session.clone(), call.clone()));
        if let Some(hold) = s.held.remove(call) {
            let mut h = lock(&hold);
            h.cancelled = true;
            if let Some(w) = h.waker.take() {
                w.wake();
            }
        }
    }

    fn deadline_ms(&self, _owner: &AppId, handle: &str) -> Option<u64> {
        lock(&self.state).deadlines.get(handle).copied()
    }

    fn revision(&self) -> u64 {
        lock(&self.state).revision
    }
}
