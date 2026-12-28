// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Artifacts, activity, and the engine-only calls: recovery,
//! client connection changes and shutdown.

use crate::exec::lock;
use crate::host::{Host, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::Input as LoopInput;
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

impl Host {
    /// An artifact version (the latest when `version` is `None`): metadata
    /// from the log, body from the blob store.
    pub fn get_artifact(
        &self,
        caller: &Caller,
        artifact: &ArtifactId,
        version: Option<u32>,
    ) -> Fut<'_, ArtifactVersion> {
        let (me, caller, artifact) = (self.0.clone(), caller.clone(), artifact.clone());
        Box::pin(async move {
            let slots: Vec<Arc<Slot>> = lock(&me.state)
                .sessions
                .values()
                .filter(|s| caller.scope.sees(&s.app))
                .cloned()
                .collect();
            let meta = slots
                .iter()
                .flat_map(|s| artifacts(s))
                .filter(|a| a.artifact == artifact && version.is_none_or(|v| v == a.version))
                .max_by_key(|a| a.version)
                .ok_or(HostError::NotFound)?;
            let blob = me.deps.blobs.get(&meta.blob).await?;
            if !caller.scope.sees(&blob.owner) {
                return Err(HostError::NotFound);
            }
            Ok(ArtifactVersion {
                meta,
                bytes: blob.bytes,
            })
        })
    }

    /// Every artifact version a session wrote.
    pub fn list_artifacts(
        &self,
        caller: &Caller,
        session: &SessionId,
    ) -> Fut<'_, Vec<ArtifactEvent>> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &session).await?;
            Ok(artifacts(&slot))
        })
    }

    /// The audit record of every tool call and approval (shell only).
    pub fn activity(&self, caller: &Caller, app: Option<AppId>) -> Fut<'_, Vec<AuditRecord>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            if caller.scope != Scope::Shell {
                return Err(HostError::Unauthorized);
            }
            let st = lock(&me.state);
            Ok(st
                .audit
                .iter()
                .filter(|r| app.as_ref().is_none_or(|a| a == &r.app))
                .cloned()
                .collect())
        })
    }

    /// Engine start: load every session, sealing interrupted turns,
    /// helpers before the sessions that delegated to them. A
    /// session that cannot be loaded is left as it is, with an audit
    /// record (`session.recover_failed`), and the rest still load. Returns
    /// how many loaded.
    pub fn recover(&self) -> Fut<'_, u64> {
        let me = self.0.clone();
        Box::pin(async move {
            let mut metas = harness_log::all_meta(&*me.deps.store, None).await?;
            // Helpers are sealed before their parents.
            metas.sort_by_key(|m| m.class != SessionClass::Delegated);
            let shell = Caller::shell();
            let mut loaded = 0;
            for m in &metas {
                match me.load(&shell, &m.id).await {
                    Ok(_) => loaded += 1,
                    Err(e) => {
                        // A watch the desktop runs for it, and a capture the
                        // listener holds for it, are stopped all the same.
                        me.unwatch_orphan(&m.id).await;
                        me.unhear_orphans(&m.id, Vec::new()).await;
                        lock(&me.state).audit.push(AuditRecord {
                            session: m.id.clone(),
                            app: m.app.clone(),
                            seq: 0,
                            at: me.now(),
                            kind: "session.recover_failed".into(),
                            call: None,
                            detail: format!("{e:?}"),
                        });
                    }
                }
            }
            Ok(loaded)
        })
    }

    /// The broker saw an app connect.
    pub fn client_connected(&self, app: &AppId) -> BoxFuture<'_, ()> {
        self.client_change(app.clone(), LoopInput::ClientBack)
    }

    /// The broker saw an app disconnect.
    pub fn client_disconnected(&self, app: &AppId) -> BoxFuture<'_, ()> {
        self.client_change(app.clone(), LoopInput::ClientGone)
    }

    fn client_change(&self, app: AppId, input: LoopInput) -> BoxFuture<'_, ()> {
        let me = self.0.clone();
        Box::pin(async move {
            let slots: Vec<Arc<Slot>> = lock(&me.state)
                .sessions
                .values()
                .filter(|s| s.app == app)
                .cloned()
                .collect();
            for s in slots {
                me.apply(&s, input.clone()).await;
            }
        })
    }

    /// Engine stop: cancel in-flight turns, end every command and
    /// process the sessions have running, and flush.
    pub fn shutdown(&self) -> BoxFuture<'_, ()> {
        let me = self.0.clone();
        Box::pin(async move {
            me.stopping.store(true, std::sync::atomic::Ordering::SeqCst);
            let slots: Vec<Arc<Slot>> = lock(&me.state).sessions.values().cloned().collect();
            for s in &slots {
                if lock(&s.lp).running() {
                    me.apply(s, LoopInput::Cancel).await;
                }
                me.interrupt_captures(s).await;
            }
            // No process outlives the engine, also one of an idle session.
            let ids: Vec<SessionId> = slots.iter().map(|s| s.id.clone()).collect();
            me.end_processes(&ids).await;
            for s in &slots {
                me.flush(s).await;
            }
        })
    }
}

fn artifacts(slot: &Slot) -> Vec<ArtifactEvent> {
    lock(&slot.lp)
        .events()
        .iter()
        .filter(|e| e.session == slot.id)
        .filter_map(|e| match &e.event {
            Event::Artifact(a) => Some(a.clone()),
            _ => None,
        })
        .collect()
}
