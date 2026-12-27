// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connectors kit (`docs/tools.md`): `connections` lists the person's
//! connected apps and their operations, `connection_read` runs an
//! operation a reviewed connector marks as only reading, and
//! `connection_act` runs every other one, which policy asks about.
//!
//! The kit fetches the owner's connections and operations once a turn
//! and answers the listing, every call of that turn and the host's gate
//! from it.
//! Everything a connector says is outside content: it reaches the model
//! only in results.

mod call;
pub mod contract;
mod fake;
mod list;

pub use call::ConnTool;
pub use fake::ScriptedConnections;
pub use list::{fields_text, is_read, list_text, name_ok, Listed};

use crate::services::{Connections, Operation};
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_tools::deadline::{clamp_connection, CONNECTION_MS};
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

/// A turn's view of the owner's connections.
type Snapshot = Arc<Vec<Listed>>;

/// A session's snapshot: the turn it was taken in, and the order its
/// fetch started in.
type Held = (TurnId, u64, Snapshot);

/// What the three tools share: the service and each session's latest
/// snapshot.
pub(crate) struct Shared {
    pub(crate) service: Arc<dyn Connections>,
    snapshots: Mutex<BTreeMap<SessionId, Held>>,
    /// Counts fetches as they start.
    started: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    /// The owner's connections for this call: the turn's snapshot, taken
    /// now when the turn has none. A call outside a turn fetches afresh.
    /// A fetch that started before the held one's replaces nothing, so a
    /// late call of an earlier turn never takes the place of this turn's.
    pub(crate) async fn snapshot(
        &self,
        app: &AppId,
        session: &SessionId,
        turn: Option<&TurnId>,
    ) -> Snapshot {
        if let Some(t) = turn {
            if let Some((at, _, snap)) = lock(&self.snapshots).get(session) {
                if at == t {
                    return snap.clone();
                }
            }
        }
        let order = self.started.fetch_add(1, SeqCst);
        let mut all = Vec::new();
        for connection in self.service.list(app).await {
            let mut operations = self.service.operations(app, &connection.handle).await;
            if operations.is_empty() {
                operations = connection.operations.iter().map(|n| named(n)).collect();
            }
            all.push(Listed {
                connection,
                operations,
            });
        }
        let snap = Arc::new(all);
        if let Some(t) = turn {
            let mut held = lock(&self.snapshots);
            if held.get(session).is_none_or(|(_, o, _)| *o < order) {
                held.insert(session.clone(), (t.clone(), order, snap.clone()));
            }
        }
        snap
    }

    /// The deadline of a call to `handle`: the engine's for it, clamped
    /// to 1 s to 10 min, else 60 s. A listing has the 60 s.
    pub(crate) fn deadline_ms(&self, app: &AppId, handle: Option<&str>) -> u64 {
        handle
            .and_then(|h| self.service.deadline_ms(app, h))
            .map_or(CONNECTION_MS, clamp_connection)
    }
}

/// An operation known only by its name: it acts, and takes any input.
fn named(name: &str) -> Operation {
    Operation {
        name: name.into(),
        description: String::new(),
        input_schema: Value::object([("type", Value::from("object"))]),
        reads_only: false,
    }
}

/// The connectors kit: name `connectors`, the three tools.
pub struct ConnectorsKit {
    shared: Arc<Shared>,
    tools: Vec<Arc<dyn Tool>>,
}

impl ConnectorsKit {
    /// The kit over `service`. Kept results go to the host's store; the
    /// kit marks its call results as kept.
    pub fn new(service: Arc<dyn Connections>) -> Arc<Self> {
        let shared = Arc::new(Shared {
            service,
            snapshots: Mutex::new(BTreeMap::new()),
            started: AtomicU64::new(0),
        });
        let tools = call::tools(&shared);
        Arc::new(Self { shared, tools })
    }
}

impl ConnectorsKit {
    /// Take the session's snapshot of `turn` now, unless it has one: the
    /// host does it at a reply's first call of `connection_act`, before
    /// the call runs, so the turn's calls and the gate share one fetch.
    pub fn prime(&self, app: AppId, session: SessionId, turn: TurnId) -> BoxFuture<'static, ()> {
        let shared = self.shared.clone();
        Box::pin(async move {
            shared.snapshot(&app, &session, Some(&turn)).await;
        })
    }

    /// The label of `handle` and whether the engine vouches for it, from
    /// the session's snapshot of `turn`; `None` when that snapshot does
    /// not hold it, or the session has none taken in that turn.
    pub fn known(
        &self,
        session: &SessionId,
        turn: &TurnId,
        handle: &str,
    ) -> Option<(String, bool)> {
        let held = lock(&self.shared.snapshots);
        let (_, _, snap) = held.get(session).filter(|(at, _, _)| at == turn)?;
        let l = snap.iter().find(|l| l.connection.handle == handle)?;
        Some((l.connection.label.clone(), l.connection.verified))
    }
}

impl Kit for ConnectorsKit {
    fn name(&self) -> &'static str {
        harness_core::kits::connectors::KIT
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.tools.clone()
    }

    /// The service is told to give the call up.
    fn stop(&self, session: &SessionId, call: &CallId) {
        self.shared.service.cancel(session, call);
    }

    /// A cancelled call ends when the service gives it up.
    fn stops_calls(&self) -> bool {
        true
    }

    /// The kit stores nothing.
    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn drop_sessions(&self, sessions: &[SessionId]) {
        let mut held = lock(&self.shared.snapshots);
        for s in sessions {
            held.remove(s);
        }
    }

    fn revision(&self) -> u64 {
        self.shared.service.revision()
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

/// The three tools over a service, outside any kit.
#[deprecated(note = "register ConnectorsKit")]
pub fn connected(service: Arc<dyn Connections>) -> Vec<Arc<dyn Tool>> {
    ConnectorsKit::new(service).tools.clone()
}
