// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Service traits for the tools of later waves, each with an in-memory
//! fake. The engine implements them; secrets never pass through them:
//! tools receive handles.
//!
//! | Trait | Tools | Wave |
//! | --- | --- | --- |
//! | [`ArtifactStore`] | artifact create, update, read | 3 |
//! | [`Connections`] | connected apps: `connections`, `connection_read`, `connection_act` | now |

use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::Asker;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// A service failure, readable by the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceError {
    /// A stable code.
    pub code: String,
    /// A sentence.
    pub message: String,
}

impl ServiceError {
    /// An error with this code and sentence.
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Artifacts a session writes. Versions start at 1.
pub trait ArtifactStore: Send + Sync {
    /// Write a new version (or the first) of an artifact.
    fn put(
        &self,
        session: &SessionId,
        artifact: Option<ArtifactId>,
        title: &str,
        media_type: &str,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<ArtifactEvent, ServiceError>>;
    /// Read an artifact's latest version.
    fn get(
        &self,
        session: &SessionId,
        artifact: &ArtifactId,
    ) -> BoxFuture<'_, Result<Vec<u8>, ServiceError>>;
}

/// An artifact's owner session and its versions.
type Versions = (SessionId, Vec<Vec<u8>>);

/// An in-memory artifact store.
#[derive(Debug, Default)]
pub struct FakeArtifacts {
    items: Mutex<BTreeMap<ArtifactId, Versions>>,
    failing: std::sync::atomic::AtomicBool,
}

impl FakeArtifacts {
    /// Every write fails from now on, or works again.
    pub fn fail(&self, on: bool) {
        self.failing.store(on, std::sync::atomic::Ordering::Relaxed);
    }
}

impl ArtifactStore for FakeArtifacts {
    fn put(
        &self,
        session: &SessionId,
        artifact: Option<ArtifactId>,
        title: &str,
        media_type: &str,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<ArtifactEvent, ServiceError>> {
        if self.failing.load(std::sync::atomic::Ordering::Relaxed) {
            return ready(Err(ServiceError::new(
                "artifact.failed",
                "The store failed.",
            )));
        }
        let mut items = lock(&self.items);
        let id = artifact.unwrap_or_else(|| ArtifactId::new(format!("art_{:04}", items.len() + 1)));
        let entry = items
            .entry(id.clone())
            .or_insert_with(|| (session.clone(), Vec::new()));
        if &entry.0 != session {
            return ready(Err(ServiceError::new(
                "artifact.not_found",
                "No such artifact.",
            )));
        }
        let size = bytes.len() as u64;
        entry.1.push(bytes);
        let version = entry.1.len() as u32;
        ready(Ok(ArtifactEvent {
            artifact: id.clone(),
            version,
            op: if version == 1 {
                ArtifactOp::Create
            } else {
                ArtifactOp::Update
            },
            title: title.into(),
            media_type: media_type.into(),
            blob: BlobId::new(format!("{id}_v{version}")),
            bytes: size,
            call: None,
        }))
    }

    fn get(
        &self,
        session: &SessionId,
        artifact: &ArtifactId,
    ) -> BoxFuture<'_, Result<Vec<u8>, ServiceError>> {
        let items = lock(&self.items);
        ready(match items.get(artifact) {
            Some((owner, versions)) if owner == session => {
                Ok(versions.last().cloned().unwrap_or_default())
            }
            _ => Err(ServiceError::new("artifact.not_found", "No such artifact.")),
        })
    }
}

/// Whether a connection can be used now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnState {
    /// It can be called.
    #[default]
    Ready,
    /// The person must sign in again; no call is sent.
    NeedsSignIn,
    /// It cannot be reached; no call is sent.
    Offline,
}

/// A connected app the person authorized, by handle (never a secret).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    /// The handle tools use.
    pub handle: String,
    /// What it is, for the person.
    pub label: String,
    /// Operations it allows.
    pub operations: Vec<String>,
    /// Whether it can be used now.
    pub state: ConnState,
    /// The engine vouches for who operates the connector. Set by the
    /// engine only.
    pub verified: bool,
}

impl Connection {
    /// A ready, verified connection.
    pub fn new(handle: &str, label: &str, operations: &[&str]) -> Self {
        Self {
            handle: handle.into(),
            label: label.into(),
            operations: operations.iter().map(|o| (*o).to_owned()).collect(),
            state: ConnState::Ready,
            verified: true,
        }
    }
}

/// One call to a service.
#[derive(Clone)]
pub struct ConnCall {
    /// The app whose connection it is.
    pub owner: AppId,
    /// The session the call is of.
    pub session: SessionId,
    /// The call's id, which a cancel names.
    pub call: CallId,
    /// The connection's handle.
    pub handle: String,
    /// The operation's name.
    pub operation: String,
    /// The operation's input.
    pub input: Value,
    /// The deadline the host armed, when the engine set none of its own.
    pub deadline_ms: u64,
    /// Asks the person during the call, when someone can be asked.
    pub asker: Option<Arc<dyn Asker>>,
}

impl std::fmt::Debug for ConnCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnCall")
            .field("owner", &self.owner)
            .field("session", &self.session)
            .field("call", &self.call)
            .field("handle", &self.handle)
            .field("operation", &self.operation)
            .field("input", &self.input)
            .field("deadline_ms", &self.deadline_ms)
            .field("asker", &self.asker.is_some())
            .finish()
    }
}

/// One operation a connection offers, as the model is shown it.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    /// The name `call` takes.
    pub name: String,
    /// What it does, in the server's words.
    pub description: String,
    /// Its input, as a JSON schema.
    pub input_schema: Value,
    /// It only reads: offered through `connection_read`, which runs
    /// without asking. Everything else goes through `connection_act`.
    pub reads_only: bool,
}

/// Connected apps.
pub trait Connections: Send + Sync {
    /// The connections an owner may use.
    fn list(&self, owner: &AppId) -> BoxFuture<'_, Vec<Connection>>;
    /// Whether the connection tools are worth offering a new session of
    /// `owner`: false when it has nothing connected, so a small model is
    /// not handed tools it cannot use. Answered from what the service
    /// already holds, without waiting. Yes by default.
    fn offered(&self, _owner: &AppId) -> bool {
        true
    }
    /// The operations of one of an owner's connections. None by default:
    /// an implementation that knows them says so here.
    fn operations(&self, _owner: &AppId, _handle: &str) -> BoxFuture<'_, Vec<Operation>> {
        ready(Vec::new())
    }
    /// Run an operation through a connection.
    fn call(
        &self,
        owner: &AppId,
        handle: &str,
        operation: &str,
        input: Value,
    ) -> BoxFuture<'_, Result<Value, ServiceError>>;
    /// Run an operation with what the call carries. Default: `call`.
    fn call_with(&self, c: ConnCall) -> BoxFuture<'_, Result<Value, ServiceError>> {
        Box::pin(async move {
            let ConnCall {
                owner,
                handle,
                operation,
                input,
                ..
            } = c;
            self.call(&owner, &handle, &operation, input).await
        })
    }
    /// Tell the service to give up a call. Sends one notice; does not
    /// wait.
    fn cancel(&self, _session: &SessionId, _call: &CallId) {}
    /// An engine-set deadline for a connection, in ms.
    fn deadline_ms(&self, _owner: &AppId, _handle: &str) -> Option<u64> {
        None
    }
    /// Raised when any owner's connections or operations changed.
    fn revision(&self) -> u64 {
        0
    }
}

/// Fixed connections that echo their input.
#[derive(Debug, Default)]
pub struct FakeConnections {
    /// Connections, per owner.
    pub by_owner: BTreeMap<AppId, Vec<Connection>>,
}

impl Connections for FakeConnections {
    fn list(&self, owner: &AppId) -> BoxFuture<'_, Vec<Connection>> {
        ready(self.by_owner.get(owner).cloned().unwrap_or_default())
    }

    fn call(
        &self,
        owner: &AppId,
        handle: &str,
        operation: &str,
        input: Value,
    ) -> BoxFuture<'_, Result<Value, ServiceError>> {
        let allowed = self
            .by_owner
            .get(owner)
            .and_then(|cs| cs.iter().find(|c| c.handle == handle))
            .is_some_and(|c| c.operations.iter().any(|o| o == operation));
        ready(if allowed {
            Ok(Value::object([
                ("operation", Value::from(operation)),
                ("input", input),
            ]))
        } else {
            Err(ServiceError::new(
                "connection.denied",
                "That connection does not allow this.",
            ))
        })
    }
}
