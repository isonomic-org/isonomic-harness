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
///
/// [`open`](Self::open), [`stop`](Self::stop),
/// [`drop_sessions`](Self::drop_sessions) and [`heard`](Self::heard) run
/// on the host's own path: `heard` inside a session's flush, while the
/// session's loop is held. They must not block: any I/O they need goes to
/// a task of the kit's own.
pub trait Kit: Send + Sync {
    /// The kit's name: one of `harness_core::offer::KITS`, or a name of
    /// its own for a kit with no preset entry (`skills`).
    fn name(&self) -> &'static str;

    /// The tools a new session of `app` could be offered. The host's offer
    /// filters still choose among them.
    fn tools(&self, app: &AppId, session: &SessionId, class: &SessionClass) -> Vec<Arc<dyn Tool>>;

    /// A session was created or loaded (`from` is `None`), or forked from
    /// `from`; `log` is its history so far. Runs on the host's path: must
    /// not block.
    fn open(&self, _session: &SessionId, _from: Option<&SessionId>, _log: &[SessionEvent]) {}

    /// A call of the session was cancelled: stop its work. Every kit is
    /// told, whichever kit the call is of. Runs on the host's path: must
    /// not block; the work itself may end later.
    fn stop(&self, _session: &SessionId, _call: &CallId) {}

    /// Whether a cancelled call of this kit's tools ends by itself once
    /// [`stop`](Self::stop) asks it to. If so, the host lets the call's
    /// work run to its end (and keeps its task until then) instead of
    /// dropping it at once; the call's result is still the cancellation.
    /// A kit whose calls hold something that must be let go in order (a
    /// process, a command) answers yes. `false` by default. The host
    /// asks it for a tool that names this kit in `Tool::kit`; a call of
    /// a tool that names no kit is dropped at once.
    fn stops_calls(&self) -> bool {
        false
    }

    /// These sessions were archived, or the engine is stopping: end their
    /// background work. Keeps their data.
    fn end<'a>(&'a self, _sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        ready(())
    }

    /// These sessions are being purged: delete what was kept for them.
    /// Their work has ended and every call of theirs has stopped.
    ///
    /// `Ok(())` once nothing of theirs is kept. `Err` is a readable
    /// sentence: the purge stops at the first kit that fails, answers
    /// with it, and the next purge of the same sessions comes here again,
    /// so forgetting must be safe to repeat. Required: a kit that keeps
    /// nothing returns `Ok(())`.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>>;

    /// The host let go of these sessions: they were purged, or never
    /// admitted. Drop what the kit holds in memory for them (not what it
    /// stores: that is [`forget`](Self::forget)'s). Runs however a purge
    /// ends, also when a store or a kit's `forget` failed. Runs on the
    /// host's path: must not block.
    fn drop_sessions(&self, _sessions: &[SessionId]) {}

    /// A message the person sent was logged in the session. Only the
    /// content of a `user` event comes here: never a tool's result or the
    /// model's words. Runs inside the session's flush: must not block.
    fn heard(&self, _session: &SessionId, _content: &[Block]) {}

    /// A child session was forked from `parent` at `seq`. Called before
    /// [`open`](Self::open) of the child. Runs on the host's path: must
    /// not block.
    fn fork(&self, _parent: &SessionId, _seq: Seq, _child: &SessionId) {}

    /// A `compacted` event was written in the session. Runs on the host's
    /// path: must not block.
    fn compacted(&self, _session: &SessionId) {}

    /// A counter the kit raises when its tool set changed because of a
    /// person or the engine's settings, never because of a call. The host
    /// compares it at a turn boundary and offers the tools again when it
    /// moved. 0 by default.
    fn revision(&self) -> u64 {
        0
    }

    /// The kit itself, so a host that works with one kit's own type can
    /// find it among its kits by downcasting (`Some(self)`). `None` by
    /// default: the kit is then only reached through this trait.
    fn as_any(&self) -> Option<&dyn Any> {
        None
    }
}
