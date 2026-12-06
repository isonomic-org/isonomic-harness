// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Purge: every trace of an app's sessions goes (`docs/host-api.md`).
//!
//! Only the shell purges: a purge also takes the app's audit records and
//! its meter, which an app must not be able to clear for itself.
//!
//! While an app is purged it gets no new session and loads none, and a
//! purged session saves and publishes nothing more. The purge takes the
//! sessions the store lists and the ones the host holds, and looks again
//! until it finds none, so a session that was being created as the purge
//! began goes too. A session whose load began before a purge ended is
//! not kept either.
//!
//! When one of the engine's stores fails, the purge answers its error.
//! The host then holds none of the app's sessions; what the stores still
//! have is found by the next purge, since a session's row goes last.

use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_log::StoreError;
use harness_loop::Input as LoopInput;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

/// How many times a purge looks for sessions that appeared meanwhile.
const PASSES: usize = 4;

/// An app's purge in progress. Dropping it lets the app in again, however
/// the purge ended.
struct Purging<'a> {
    host: &'a Inner,
    app: &'a AppId,
}

impl Drop for Purging<'_> {
    fn drop(&mut self) {
        let mut st = lock(&self.host.state);
        st.purging.remove(self.app);
        st.purges += 1;
        let ended = st.purges;
        st.last_purge.insert(self.app.clone(), ended);
    }
}

impl Inner {
    /// How many purges have ended. A load takes this before it reads the
    /// store, and hands it to `admit`.
    pub(crate) fn purges(&self) -> u64 {
        lock(&self.state).purges
    }

    /// Hold `slot` as session `id`, unless its app is being purged: then
    /// the session is not kept and the call answers `NotFound`. So does a
    /// session read from the store when a purge of its app has ended
    /// since `read_at` (`purges()` before the read): what was read is
    /// gone. A session already held under `id` stays, and is the one
    /// returned.
    pub(crate) fn admit(
        &self,
        id: &SessionId,
        slot: Arc<Slot>,
        read_at: Option<u64>,
    ) -> Result<Arc<Slot>, HostError> {
        {
            let mut st = lock(&self.state);
            let ended = st.last_purge.get(&slot.app).copied();
            let stale = read_at.is_some_and(|at| ended.is_some_and(|e| e > at));
            if !st.purging.contains(&slot.app) && !stale {
                return Ok(st.sessions.entry(id.clone()).or_insert(slot).clone());
            }
        }
        // What was set up for the session before it got here goes with it.
        self.forget_grants(std::slice::from_ref(id));
        Err(HostError::NotFound)
    }

    /// The app's sessions: the store's rows and the ones held in memory.
    async fn sessions_of(&self, app: &AppId) -> Result<Vec<SessionId>, HostError> {
        let metas = self.deps.store.list_meta(Some(app)).await?;
        let mut ids: Vec<SessionId> = metas.into_iter().map(|m| m.id).collect();
        let st = lock(&self.state);
        let held = st.sessions.values().filter(|s| &s.app == app);
        ids.extend(held.map(|s| s.id.clone()));
        ids.sort();
        ids.dedup();
        Ok(ids)
    }

    /// Delete what the engine's stores hold for the sessions. The log and
    /// the rows go last: while anything of a session is left its row is,
    /// so a purge that failed part way finds the session again.
    async fn delete_stored(&self, ids: &[SessionId]) -> Result<(u64, u64), HostError> {
        if let Some(fs) = &self.deps.files {
            let kept = fs.forget(ids).await;
            kept.map_err(|e| StoreError::Backend(format!("{}: {}", e.code, e.message)))?;
        }
        let blobs = self.deps.blobs.delete_for(ids).await?;
        let events = self.deps.store.purge(ids).await?;
        Ok((events, blobs))
    }

    /// Stop the sessions, delete what the engine's stores hold for them,
    /// and drop what the host holds, which goes even when a store fails:
    /// a stopped session is not left held. Returns the events and blobs
    /// deleted.
    async fn purge_sessions(self: &Arc<Self>, ids: &[SessionId]) -> Result<(u64, u64), HostError> {
        for id in ids {
            let Some(slot) = self.slot(id) else { continue };
            if lock(&slot.lp).running() {
                self.apply(&slot, LoopInput::Cancel).await;
            }
            slot.failed.store(true, SeqCst);
            slot.purged.store(true, SeqCst);
            self.stop_work(&slot);
            lock(&slot.outbox).clear();
        }
        let deleted = self.delete_stored(ids).await;
        self.forget_grants(ids);
        let mut st = lock(&self.state);
        for id in ids {
            if let Some(slot) = st.sessions.remove(id) {
                slot.hub.close();
            }
        }
        st.approvals.drop_sessions(ids);
        st.decided.retain(|(s, _)| !ids.contains(s));
        st.questions.retain(|(s, _)| !ids.contains(s));
        st.client_calls.retain(|(s, _)| !ids.contains(s));
        deleted
    }

    /// Purge the app's sessions, pass after pass, into `report`.
    async fn purge_app(
        self: &Arc<Self>,
        app: &AppId,
        report: &mut PurgeReport,
    ) -> Result<(), HostError> {
        let mut seen: Vec<SessionId> = Vec::new();
        for _ in 0..PASSES {
            let ids = self.sessions_of(app).await?;
            if ids.is_empty() {
                break;
            }
            let (events, blobs) = self.purge_sessions(&ids).await?;
            report.events += events;
            report.blobs += blobs;
            seen.extend(ids);
        }
        seen.sort();
        seen.dedup();
        report.sessions = seen.len() as u64;
        Ok(())
    }
}

impl Host {
    /// Delete every session of the named app: in-flight turns stop first,
    /// then the files kit's kept pre-images, blobs, logs, remembered
    /// approvals, the app's audit records and its meter go. Nothing else
    /// is touched. Shell only: an app gets `Unauthorized`, whichever app
    /// it names, since a purge would hand it its budget back and erase
    /// the record of what it did. While it runs the app can create and
    /// open no session (`NotFound`); a second purge of the app meanwhile
    /// reports nothing.
    ///
    /// When a store fails the error is the answer. The sessions the purge
    /// stopped are no longer held, and their subscribers end; what is
    /// left in the stores loads again and is found by the next purge. The
    /// audit records stay until a purge completes. The meter goes either
    /// way: it is rebuilt from the logs as sessions load.
    pub fn purge(
        &self,
        caller: &Caller,
        app: &AppId,
    ) -> BoxFuture<'_, Result<PurgeReport, HostError>> {
        let (me, caller, app) = (self.0.clone(), caller.clone(), app.clone());
        Box::pin(async move {
            if caller.scope != Scope::Shell {
                return Err(HostError::Unauthorized);
            }
            let mut report = PurgeReport {
                sessions: 0,
                events: 0,
                blobs: 0,
            };
            if !lock(&me.state).purging.insert(app.clone()) {
                return Ok(report);
            }
            let _purging = Purging {
                host: &me,
                app: &app,
            };
            let done = me.purge_app(&app, &mut report).await;
            let mut st = lock(&me.state);
            st.app_meters.remove(&app);
            done?;
            st.audit.retain(|r| r.app != app);
            Ok(report)
        })
    }
}
