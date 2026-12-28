// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's memory page (rules MEM-11): list, revise, delete, delete
//! a shelf, pin, export and pause. No model reaches these, and none
//! writes a session event; an open session sees a change at its next
//! turn.
//!
//! The shell reaches the user's shelf and, with `filter.app`, that app's
//! shelves. An app reaches its own shelf and its agents' notes of every
//! preset; a View, and any app that names the user's shelf, gets
//! `Unauthorized`. An id outside reach is `NotFound`.

use crate::host::{Host, Inner};
use crate::memory_api::{memory_error, refused, Reach};
use crate::types::*;
use crate::types_memory::{MemoryFilter, MemoryRow};
use harness_core::future::BoxFuture;
use harness_core::text::{fold, shows};
use harness_core::*;
use harness_memory::find::id_order;
use harness_memory::never_store::{self, Checked};
use harness_memory::ops::{self, one_line, Wrote};
use harness_memory::{Memory, Origin, Place, Write};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The most rows of one page.
const LIMIT_MAX: u32 = 100;

fn row(m: &Memory, created: Millis) -> MemoryRow {
    let (app, preset) = match m.place.scope {
        MemoryScope::Agent => match m.place.owner.rsplit_once('/') {
            Some((app, agent)) => (AppId::from(app), Some(PresetId::from(agent))),
            None => (
                AppId::from(""),
                Some(PresetId::from(m.place.owner.as_str())),
            ),
        },
        _ => (AppId::from(m.place.owner.as_str()), None),
    };
    MemoryRow {
        id: m.reference.id.clone(),
        scope: m.place.scope.clone(),
        app,
        preset,
        text: m.text.clone(),
        revision: m.reference.revision,
        created,
        updated: m.at,
        used: m.used,
        pinned: m.pinned,
        session: m.source.as_ref().map(|s| s.session.clone()),
        evidence_seq: m.source.as_ref().map(|s| s.seq),
        tainted: m.tainted,
    }
}

/// `<updated>:<id>`, or `InvalidInput`.
fn cursor(text: &str) -> Result<(Millis, MemoryId), HostError> {
    let bad = || HostError::InvalidInput("The cursor is not one this call gave.".into());
    let (at, id) = text.split_once(':').ok_or_else(bad)?;
    Ok((at.parse().map_err(|_| bad())?, MemoryId::from(id)))
}

fn unauthorized_user(reach: &Reach, scope: Option<&MemoryScope>) -> bool {
    !reach.shell && scope == Some(&MemoryScope::User)
}

impl Inner {
    /// The shelves of `app`'s agents: one per preset its sessions ran.
    async fn agent_shelves(&self, app: &AppId) -> Result<Vec<Place>, HostError> {
        let metas = harness_log::all_meta(&*self.deps.store, Some(app)).await?;
        let mut presets: Vec<PresetId> = metas.into_iter().map(|m| m.preset.id).collect();
        presets.sort();
        presets.dedup();
        let shelf = |p: &PresetId| Place::agent_of(app.as_str(), p.as_str());
        Ok(presets.iter().map(shelf).collect())
    }

    /// The shelves a page call reaches, narrowed to `scope`.
    async fn shelves(
        &self,
        caller: &Caller,
        scope: Option<&MemoryScope>,
        app: Option<&AppId>,
    ) -> Result<Vec<Place>, HostError> {
        if crate::recall::is_view(caller) {
            return Err(HostError::Unauthorized);
        }
        let reach = self.reach(caller)?;
        if unauthorized_user(&reach, scope) {
            return Err(HostError::Unauthorized);
        }
        let app = match &caller.scope {
            Scope::App { app, .. } => Some(app.clone()),
            Scope::Shell => app.cloned(),
        };
        let mut out = Vec::new();
        if reach.shell && app.is_none() {
            out.push(Place::user());
        }
        if reach.shell && app.is_some() && scope.is_some_and(|s| *s == MemoryScope::User) {
            out.push(Place::user());
        }
        if let Some(app) = &app {
            if reach.shell || reach.agents_of.is_some() {
                out.push(Place::app(app.as_str(), None));
                out.extend(self.agent_shelves(app).await?);
            }
        }
        out.retain(|p| scope.is_none_or(|s| *s == p.scope));
        Ok(out)
    }

    /// Every row on `shelves`, ordered by `updated` newest first, then id
    /// highest first.
    async fn rows(&self, shelves: &[Place]) -> Result<Vec<MemoryRow>, HostError> {
        let store = self.recall_or_off()?.store().clone();
        let mut out = Vec::new();
        for shelf in shelves {
            for m in store.list(shelf).await {
                let created = store.revisions(&m.reference.id).await;
                let created = created.first().map_or(m.at, |f| f.at);
                out.push(row(&m, created));
            }
        }
        out.sort_by_key(|r| std::cmp::Reverse((r.updated, id_order(&r.id))));
        Ok(out)
    }
}

impl Host {
    /// The memories the caller's page shows, a page at a time.
    pub fn memories_list(&self, caller: &Caller, filter: MemoryFilter) -> Fut<'_, Page<MemoryRow>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let limit = match filter.limit {
                0 => 50,
                n if n > LIMIT_MAX => {
                    return Err(HostError::InvalidInput("At most 100 rows a page.".into()))
                }
                n => n,
            } as usize;
            let after = filter.cursor.as_deref().map(cursor).transpose()?;
            let shelves = me
                .shelves(&caller, filter.scope.as_ref(), filter.app.as_ref())
                .await?;
            let words: Vec<String> = filter
                .text
                .as_deref()
                .map(|t| fold(t).split_whitespace().map(str::to_owned).collect())
                .unwrap_or_default();
            let rows: Vec<MemoryRow> = me
                .rows(&shelves)
                .await?
                .into_iter()
                .filter(|r| {
                    let text = fold(&r.text);
                    words.iter().all(|w| text.contains(w.as_str()))
                })
                .filter(|r| {
                    after
                        .as_ref()
                        .is_none_or(|(at, id)| (r.updated, id_order(&r.id)) < (*at, id_order(id)))
                })
                .collect();
            let more = rows.len() > limit;
            let items: Vec<MemoryRow> = rows.into_iter().take(limit).collect();
            let next = match (more, items.last()) {
                (true, Some(last)) => Some(format!("{}:{}", last.updated, last.id)),
                _ => None,
            };
            Ok(Page { items, next })
        })
    }

    /// Put the person's own words in place of a memory's text: a new
    /// revision, which needs no quote and is never tainted.
    pub fn memories_revise(
        &self,
        caller: &Caller,
        id: &MemoryId,
        text: String,
    ) -> Fut<'_, MemoryRow> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let recall = me.recall_or_off()?.clone();
            let reach = me.reach(&caller)?;
            let current = me.changeable(&reach, &id).await?;
            let shown: String = text.chars().filter(|c| shows(*c)).collect();
            let text = one_line(&shown);
            if let Checked::Refused { message, .. } = never_store::check(&text) {
                return Err(HostError::InvalidInput(format!("Not saved: {message}.")));
            }
            let sensitive = recall.classifier().classify(&text).await.is_some();
            let write = Write {
                place: current.place.clone(),
                text,
                kind: current.kind,
                replaces: Some(id.clone()),
                sensitive,
                origin: Origin::Person,
                source: None,
                at: me.now(),
                tainted: false,
            };
            let memory = match ops::write(recall.store().as_ref(), &write).await {
                Ok(Wrote::Saved { memory, .. } | Wrote::Revised(memory)) => memory,
                Ok(Wrote::Already(_)) => current.clone(),
                Err(r) => return Err(HostError::InvalidInput(r.text)),
            };
            me.audit_memory(&caller, "revised", &memory.reference, &memory.place.scope);
            let created = recall.store().revisions(&id).await;
            Ok(row(&memory, created.first().map_or(memory.at, |f| f.at)))
        })
    }

    /// Delete one memory with every revision.
    pub fn memories_delete(&self, caller: &Caller, id: &MemoryId) -> Fut<'_, ()> {
        let (me, caller, id) = (self.clone(), caller.clone(), id.clone());
        Box::pin(async move { me.memory_forget(&caller, &id).await.map(|_| ()) })
    }

    /// Delete every memory of one shelf: the shell the user's, an app its
    /// own or its agents' notes. Returns how many went.
    pub fn memories_delete_all(&self, caller: &Caller, scope: MemoryScope) -> Fut<'_, u64> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let shell = caller.scope == Scope::Shell;
            if shell != (scope == MemoryScope::User) {
                return Err(HostError::Unauthorized);
            }
            let shelves = me.shelves(&caller, Some(&scope), None).await?;
            let store = me.recall_or_off()?.store().clone();
            let mut gone = 0;
            for shelf in &shelves {
                for m in store.list(shelf).await {
                    me.audit_memory(&caller, "deleted", &m.reference, &m.place.scope);
                }
                gone += store.delete_all(shelf).await.map_err(memory_error)?;
            }
            Ok(gone)
        })
    }

    /// Pin a memory to the top of the block, or unpin it.
    pub fn memories_pin(&self, caller: &Caller, id: &MemoryId, pinned: bool) -> Fut<'_, ()> {
        self.memory_pin(caller, id, pinned)
    }

    /// Every memory the caller reaches, one JSON object per line with
    /// the fields of [`MemoryRow`], lowest id first. The harness writes
    /// no file: the text stays in the caller's hands.
    pub fn memories_export(&self, caller: &Caller) -> Fut<'_, String> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let shelves = me.shelves(&caller, None, None).await?;
            let mut rows = me.rows(&shelves).await?;
            rows.sort_by_key(|r| id_order(&r.id));
            let mut out = String::new();
            for r in &rows {
                out.push_str(&export_line(r));
                out.push('\n');
            }
            Ok(out)
        })
    }

    /// Pause memory everywhere, or end the pause: the shell only.
    pub fn memories_pause(&self, caller: &Caller, paused: bool) -> Fut<'_, ()> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            if caller.scope != Scope::Shell {
                return Err(HostError::Unauthorized);
            }
            let recall = me.recall_or_off()?.clone();
            match recall.resolver() {
                Some(r) => r
                    .pause(paused)
                    .await
                    .map_err(|e| refused(e.code, &e.message)),
                None => Err(refused("memory.off", "This host keeps no switches.")),
            }
        })
    }
}

fn export_line(r: &MemoryRow) -> String {
    let scope = harness_memory::ops::scope_word(&r.scope);
    serde_json::json!({
        "id": r.id.as_str(),
        "scope": scope,
        "app": r.app.as_str(),
        "preset": r.preset.as_ref().map(|p| p.as_str()),
        "text": r.text,
        "revision": r.revision,
        "created": r.created,
        "updated": r.updated,
        "used": r.used,
        "pinned": r.pinned,
        "session": r.session.as_ref().map(|s| s.as_str()),
        "evidence_seq": r.evidence_seq,
        "tainted": r.tainted,
    })
    .to_string()
}
