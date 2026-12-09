// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`Kit`]: a set of engine tools with a lifecycle, registered with the
//! host once. The host offers a kit's tools through its own filters and
//! tells every kit, in the order the kits were given, when a session
//! opens, when a call is cancelled, when sessions are archived, purged or
//! the engine stops, and when a person's message is logged.

use crate::Tool;
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use std::any::Any;
use std::sync::Arc;

/// A set of engine tools with a lifecycle, registered with the host once.
///
/// Every method but [`name`](Self::name), [`tools`](Self::tools) and
/// [`forget`](Self::forget) has a default that does nothing.
pub trait Kit: Send + Sync {
    /// The kit's name: one of `harness_core::offer::KITS`, or a name of
    /// its own for a kit with no preset entry (`skills`).
    fn name(&self) -> &'static str;

    /// The tools a new session of `app` could be offered. The host's offer
    /// filters still choose among them.
    fn tools(&self, app: &AppId, session: &SessionId, class: &SessionClass) -> Vec<Arc<dyn Tool>>;

    /// A session was created or loaded (`from` is `None`), or forked from
    /// `from`; `log` is its history so far.
    fn open(&self, _session: &SessionId, _from: Option<&SessionId>, _log: &[SessionEvent]) {}

    /// A call of the session was cancelled: stop its work. Every kit is
    /// told, whichever kit the call is of.
    fn stop(&self, _session: &SessionId, _call: &CallId) {}

    /// Whether a cancelled call of this kit's tools ends by itself once
    /// [`stop`](Self::stop) asks it to. The host then lets the call's work
    /// run to its end instead of dropping it. No by default.
    fn stops_calls(&self) -> bool {
        false
    }

    /// These sessions were archived, or the engine is stopping: end their
    /// background work. Keeps their data.
    fn end<'a>(&'a self, _sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        ready(())
    }

    /// These sessions are being purged: delete what was kept for them.
    /// Their work has ended and every call of theirs has stopped. A
    /// failure is a readable sentence; the purge then answers it, and the
    /// next purge comes here again.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>>;

    /// The host let go of these sessions: they were purged, or never
    /// admitted. Drop what the kit holds in memory for them. Runs however
    /// a purge ends, also when a store failed.
    fn drop_sessions(&self, _sessions: &[SessionId]) {}

    /// A message the person sent was logged in the session. Only the
    /// content of a `user` event comes here: never a tool's result or the
    /// model's words.
    fn heard(&self, _session: &SessionId, _content: &[Block]) {}

    /// The kit itself, for a host that works with one kit's own type.
    /// `None` by default.
    fn as_any(&self) -> Option<&dyn Any> {
        None
    }
}
