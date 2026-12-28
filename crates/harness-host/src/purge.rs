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
//! not kept either, nor is a fork of one.
//!
//! Engine tools the sessions have running are stopped, and the purge
//! waits until they have, before it deletes anything (`running`): a
//! tool that wrote after the delete would leave what no purge finds.
//!
//! When one of the engine's stores fails, the purge answers its error.
//! The host then holds none of the app's sessions; what the stores still
//! have is found by the next purge, since a session's row goes last.
//! The same holds for a purge whose caller gives up on it part way: the
//! sessions it had stopped are let go of (`Stopped`).
//!
//! One purge of an app runs at a time. A second one waits for the first
//! to end and then purges what is left, so its answer is its own: it
//! never reports success for work the first went on to fail.

use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_log::StoreError;
use harness_loop::Input as LoopInput;
use std::future::poll_fn;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::task::{Poll, Waker};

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
        st.purge_waiters.drain(..).for_each(Waker::wake);
    }
}

/// The sessions one pass of a purge stops. Dropping it drops what the
/// host holds for them, however the pass ended: when its stores failed,
/// and when the purge itself was dropped while it waited for a tool or a
/// store. A session marked as purged is never left held.
struct Stopped<'a> {
    host: &'a Inner,
    ids: &'a [SessionId],
}

impl Stopped<'_> {
    /// Stop the session for good: it saves and publishes nothing more,
    /// and its tools go no further. Nothing here waits.
    fn mark(&self, slot: &Slot) {
        slot.failed.store(true, SeqCst);
        slot.purged.store(true, SeqCst);
        self.host.stop_work(slot);
        lock(&slot.outbox).clear();
        slot.tools.halt();
    }
}

impl Drop for Stopped<'_> {
    fn drop(&mut self) {
        let (host, ids) = (self.host, self.ids);
        // A pass dropped before it reached a session still stops it: a
        // session that is let go of must not go on working.
        for id in ids {
            if let Some(slot) = host.slot(id) {
                self.mark(&slot);
            }
        }
        host.forget_sessions(ids);
        let mut st = lock(&host.state);
        for id in ids {
            if let Some(slot) = st.sessions.remove(id) {
                slot.hub.close();
            }
        }
        st.approvals.drop_sessions(ids);
        st.decided.retain(|(s, _)| !ids.contains(s));
        st.questions.retain(|(s, _)| !ids.contains(s));
        st.client_calls.retain(|(s, _)| !ids.contains(s));
        st.acted.retain(|(s, _)| !ids.contains(s));
        st.early.retain(|(s, _), _| !ids.contains(s));
        st.session_allows.retain(|a| !ids.contains(&a.session));
    }
}

/// What a session about to be held was made from, with the count taken
/// before that was read.
pub(crate) enum Read {
    /// Its log, after `purges()`.
    Log(u64),
    /// A new session's preset, after `removals()`.
    Preset(u64),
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
    /// since then, and a new one whose app's presets have left the host
    /// since its preset was read: what was read is gone. A session
    /// already held under `id` stays, and is the one returned.
    pub(crate) fn admit(
        &self,
        id: &SessionId,
        slot: Arc<Slot>,
        read: Read,
    ) -> Result<Arc<Slot>, HostError> {
        {
            let mut st = lock(&self.state);
            let after = |ended: Option<&u64>, at| ended.is_some_and(|e| *e > at);
            let stale = match read {
                Read::Log(at) => after(st.last_purge.get(&slot.app), at),
                Read::Preset(at) => after(st.last_removal.get(&slot.app), at),
            };
            if !st.purging.contains(&slot.app) && !stale {
                return Ok(st.sessions.entry(id.clone()).or_insert(slot).clone());
            }
        }
        // What was set up for the session before it got here goes with it.
        self.forget_sessions(std::slice::from_ref(id));
        Err(HostError::NotFound)
    }

    /// The app's sessions: the store's rows, the ones held in memory,
    /// and the purged ones whose log the store could not delete again.
    async fn sessions_of(&self, app: &AppId) -> Result<Vec<SessionId>, HostError> {
        let metas = harness_log::all_meta(&*self.deps.store, Some(app)).await?;
        let mut ids: Vec<SessionId> = metas.into_iter().map(|m| m.id).collect();
        let st = lock(&self.state);
        let held = st.sessions.values().filter(|s| &s.app == app);
        ids.extend(held.map(|s| s.id.clone()));
        let left = st.unpurged.iter().filter(|(_, a)| *a == app);
        ids.extend(left.map(|(id, _)| id.clone()));
        ids.sort();
        ids.dedup();
        Ok(ids)
    }

    /// Delete what the engine's stores hold for the sessions. The log and
    /// the rows go last: while anything of a session is left its row is,
    /// so a purge that failed part way finds the session again.
    async fn delete_stored(&self, ids: &[SessionId]) -> Result<(u64, u64), HostError> {
        // The sessions' processes end before anything of theirs is deleted.
        self.end_processes(ids).await;
        if let Some(screen) = self.screen.as_ref().filter(|s| s.apart) {
            screen.desktop.forget(ids).await;
        }
        let kept = self.forget_in_kits(ids).await;
        kept.map_err(StoreError::Backend)?;
        let blobs = self.deps.blobs.delete_for(ids).await?;
        let events = self.deps.store.purge(ids).await?;
        Ok((events, blobs))
    }

    /// Stop the sessions and the tools they have running, delete what the
    /// engine's stores hold for them, and drop what the host holds, which
    /// goes even when a store fails: a stopped session is not left held.
    /// Returns the events and blobs deleted.
    async fn purge_sessions(self: &Arc<Self>, ids: &[SessionId]) -> Result<(u64, u64), HostError> {
        // From here on the sessions are let go of however this ends.
        let pass = Stopped { host: self, ids };
        let mut stopped = Vec::new();
        for id in ids {
            let Some(slot) = self.slot(id) else { continue };
            if lock(&slot.lp).running() {
                self.apply(&slot, LoopInput::Cancel).await;
            }
            // A screen watch ends first, and the log says so.
            self.end_watch(&slot, harness_core::capture::CaptureStop::Cancelled)
                .await;
            pass.mark(&slot);
            stopped.push(slot);
        }
        // Nothing is deleted while a tool could still write for a session.
        for slot in &stopped {
            slot.tools.stop().await;
        }
        let deleted = self.delete_stored(ids).await;
        if deleted.is_ok() {
            let mut st = lock(&self.state);
            st.unpurged.retain(|id, _| !ids.contains(id));
        }
        if deleted.is_ok() {
            let now = self.now();
            ids.iter().for_each(|id| self.attention.purged(id, now));
        }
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
    /// waits for this one to end and then purges what is left.
    ///
    /// When a store fails the error is the answer. The sessions the purge
    /// stopped are no longer held, and their subscribers end; what is
    /// left in the stores loads again and is found by the next purge. The
    /// audit records stay until a purge completes. The meter goes either
    /// way: it is rebuilt from the logs as sessions load. A purge that is
    /// dropped before it ends leaves the same: nothing held, the rest for
    /// the next purge.
    ///
    /// The presets the app stored stay, so an app that goes on creates
    /// sessions as before; [`remove_app`](Self::remove_app) deletes them
    /// too.
    pub fn purge(
        &self,
        caller: &Caller,
        app: &AppId,
    ) -> BoxFuture<'_, Result<PurgeReport, HostError>> {
        self.purge_with(caller, app, false)
    }

    /// Delete everything kept for the named app: what
    /// [`purge`](Self::purge) deletes and, once that has worked, every
    /// preset the app stored, every version with its text, from the
    /// preset store and from the host. For an app that is removed. Shell
    /// only, as a purge is. The presets go inside the purge, while the
    /// app can create and open no session, so no session is left that
    /// was made from one of them. Meanwhile the app stores no preset
    /// (`InvalidPreset`). While a version of one of its presets is being
    /// stored, or another removal of the app runs, nothing is deleted
    /// and the answer is `InvalidInput`. When the preset store fails the
    /// error is the answer: the sessions are gone, the host keeps the
    /// presets, and the next call removes them. A call dropped while the
    /// store deletes them is made again: from the drop the host holds
    /// none of the app's presets, though the store may still hold some.
    /// After either, the app stores no preset (`InvalidPreset`) until a
    /// removal ends.
    pub fn remove_app(
        &self,
        caller: &Caller,
        app: &AppId,
    ) -> BoxFuture<'_, Result<PurgeReport, HostError>> {
        self.purge_with(caller, app, true)
    }

    fn purge_with(
        &self,
        caller: &Caller,
        app: &AppId,
        presets: bool,
    ) -> BoxFuture<'_, Result<PurgeReport, HostError>> {
        let (me, caller, app) = (self.0.clone(), caller.clone(), app.clone());
        Box::pin(async move {
            if caller.scope != Scope::Shell {
                return Err(HostError::Unauthorized);
            }
            let _removing = match presets {
                true => Some(me.removing_presets(&app).await?),
                false => None,
            };
            let mut report = PurgeReport {
                sessions: 0,
                events: 0,
                blobs: 0,
            };
            // One purge of an app at a time: a later one waits its turn.
            poll_fn(|cx| {
                let mut st = lock(&me.state);
                if st.purging.insert(app.clone()) {
                    return Poll::Ready(());
                }
                if !st.purge_waiters.iter().any(|w| w.will_wake(cx.waker())) {
                    st.purge_waiters.push(cx.waker().clone());
                }
                Poll::Pending
            })
            .await;
            let _purging = Purging {
                host: &me,
                app: &app,
            };
            let done = me.purge_app(&app, &mut report).await;
            lock(&me.state).app_meters.remove(&app);
            done?;
            if presets {
                me.drop_presets(&app).await?;
            }
            lock(&me.state).audit.retain(|r| r.app != app);
            Ok(report)
        })
    }
}
