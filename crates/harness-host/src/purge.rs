// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Purge: every trace of an app's sessions goes (`docs/host-api.md`).
//!
//! While an app is purged it gets no new session and loads none, and a
//! purged session saves and publishes nothing more. The purge takes the
//! sessions the store lists and the ones the host holds, and looks again
//! until it finds none, so a session that was being created as the purge
//! began goes too.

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
        lock(&self.host.state).purging.remove(self.app);
    }
}

impl Inner {
    /// Hold `slot` as session `id`, unless its app is being purged: then
    /// the session is not kept and the call answers `NotFound`. A session
    /// already held under `id` stays, and is the one returned.
    pub(crate) fn admit(&self, id: &SessionId, slot: Arc<Slot>) -> Result<Arc<Slot>, HostError> {
        {
            let mut st = lock(&self.state);
            if !st.purging.contains(&slot.app) {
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

    /// Stop the sessions, delete what the engine's stores hold for them,
    /// and drop what the host holds. Returns the events and blobs deleted.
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
        let events = self.deps.store.purge(ids).await?;
        let blobs = self.deps.blobs.delete_for(ids).await?;
        if let Some(fs) = &self.deps.files {
            let kept = fs.forget(ids).await;
            kept.map_err(|e| StoreError::Backend(format!("{}: {}", e.code, e.message)))?;
        }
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
        Ok((events, blobs))
    }
}

impl Host {
    /// Delete every session of the named app: in-flight turns stop first,
    /// then logs, blobs, the files kit's kept pre-images, remembered
    /// approvals, the app's audit records and its meter go. Nothing else
    /// is touched. An app may name only itself; the shell may name any
    /// app. While it runs the app can create and open no session
    /// (`NotFound`); a second purge of the app meanwhile reports nothing.
    pub fn purge(
        &self,
        caller: &Caller,
        app: &AppId,
    ) -> BoxFuture<'_, Result<PurgeReport, HostError>> {
        let (me, caller, app) = (self.0.clone(), caller.clone(), app.clone());
        Box::pin(async move {
            if caller.scope.app().is_some_and(|own| own != &app) {
                return Err(HostError::NotFound);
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
            let mut seen: Vec<SessionId> = Vec::new();
            for _ in 0..PASSES {
                let ids = me.sessions_of(&app).await?;
                if ids.is_empty() {
                    break;
                }
                let (events, blobs) = me.purge_sessions(&ids).await?;
                report.events += events;
                report.blobs += blobs;
                seen.extend(ids);
            }
            seen.sort();
            seen.dedup();
            report.sessions = seen.len() as u64;
            let mut st = lock(&me.state);
            st.audit.retain(|r| r.app != app);
            st.app_meters.remove(&app);
            Ok(report)
        })
    }
}
