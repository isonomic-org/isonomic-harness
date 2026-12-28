// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host's memory calls, for the person's memory page (the shell) and
//! for apps: list, get, put, pin, forget and reset. These are what the
//! SDK's memory interface calls; the model's tools are
//! [`crate::memory_tools`].
//!
//! The shell reaches every memory. An app reaches its own app memory and
//! its agents' notes and, with the grant, the user's (a View never the
//! user's); another app's ids
//! answer `NotFound`, and with memory off an app gets `memory.off`. A put
//! is the person's own words: it needs no evidence, still passes the
//! never-store detectors, and is flagged sensitive when the classifier
//! says so. Reset is the shell's alone. Every change has an audit record
//! that never holds the text.

use crate::exec::lock;
use crate::host::{Host, Inner};
use crate::recall::Recall;
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::text::shows;
use harness_core::*;
use harness_memory::never_store::{self, Checked};
use harness_memory::ops::{self, Wrote};
use harness_memory::{Memory, MemoryError, MemoryKind, Origin, Place, Saved, Write};
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// What [`Host::memory_list`] lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryQuery {
    /// One scope; every scope the caller reaches when `None`.
    pub scope: Option<MemoryScope>,
    /// For the shell: whose app or agent memory. An app always lists its
    /// own.
    pub app: Option<AppId>,
    /// One of the app's agents (its preset): that agent's notes are listed
    /// too, or alone with scope agent.
    pub agent: Option<PresetId>,
    /// One container of the app's memory.
    pub container: Option<String>,
    /// Words every memory listed holds; all memories when `None`.
    pub text: Option<String>,
}

/// A memory the person writes ([`Host::memory_put`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryPut {
    /// The memory this revises; a new one when `None`.
    pub id: Option<MemoryId>,
    /// The text.
    pub text: String,
    /// What it says.
    pub kind: MemoryKind,
    /// Whose it is.
    pub scope: MemoryScope,
    /// For the shell: the app, for app or agent scope.
    pub app: Option<AppId>,
    /// For agent scope: the app's agent (its preset).
    pub agent: Option<PresetId>,
    /// A container of the app's memory.
    pub container: Option<String>,
}

impl Inner {
    /// The one path the person's own text is saved by (`memory_put`,
    /// `memories_revise`): one line, refused when a character does not
    /// show (as a model's write is), the never-store detectors, the sensitive classifier, then
    /// [`ops::write`], which keeps the shelf's limits and folds
    /// duplicates. The person's text needs no quote and is never tainted.
    pub(crate) async fn person_write(
        &self,
        recall: &Recall,
        place: Place,
        text: &str,
        kind: MemoryKind,
        replaces: Option<MemoryId>,
    ) -> Result<Wrote, ops::Refused> {
        use harness_core::kits::memory::memory_errors::{INVALID, NEVER_STORE};
        let text = ops::one_line(text);
        if !text.chars().all(shows) {
            return Err(ops::Refused::new(INVALID, harness_policy::memory::HIDDEN));
        }
        if let Checked::Refused { message, .. } = never_store::check(&text) {
            return Err(ops::Refused::new(
                NEVER_STORE,
                format!("Not saved: {message}."),
            ));
        }
        let sensitive = recall.classifier().classify(&text).await.is_some();
        let write = Write {
            place,
            text,
            kind,
            replaces,
            sensitive,
            origin: Origin::Person,
            source: None,
            at: self.now(),
            tainted: false,
        };
        ops::write(recall.store().as_ref(), &write).await
    }
}

pub(crate) fn memory_error(e: MemoryError) -> HostError {
    if e.code == harness_memory::errors::NOT_FOUND {
        return HostError::NotFound;
    }
    HostError::Memory {
        code: e.code.into(),
        message: e.message,
    }
}

pub(crate) fn refused(code: &str, message: &str) -> HostError {
    HostError::Memory {
        code: code.into(),
        message: message.into(),
    }
}

/// Where a caller reads and writes.
pub(crate) struct Reach {
    pub(crate) read: Vec<Place>,
    pub(crate) write: Vec<Place>,
    /// The app whose agents' notes the caller reaches, with app memory.
    pub(crate) agents_of: Option<AppId>,
    pub(crate) shell: bool,
}

impl Reach {
    pub(crate) fn agents(&self, p: &Place) -> bool {
        self.agents_of
            .as_ref()
            .is_some_and(|a| p.is_agent_of(a.as_str()))
    }
    /// The person's page's reach (rule MEM-11.1): an app's own shelf and
    /// its agents' notes, never the user's, whatever the grant.
    pub(crate) fn page(mut self) -> Self {
        let mine = |p: &Place| p.scope != MemoryScope::User;
        self.read.retain(mine);
        self.write.retain(mine);
        self
    }
    pub(crate) fn reads(&self, p: &Place) -> bool {
        self.shell || self.agents(p) || self.read.iter().any(|r| r.holds(p))
    }
    pub(crate) fn writes(&self, p: &Place) -> bool {
        self.shell || self.agents(p) || self.write.iter().any(|w| w.holds(p))
    }
}

/// Who made a change, for the audit: the person in the shell, or an app.
fn by(caller: &Caller) -> String {
    match &caller.scope {
        Scope::Shell => "by the person in the shell".into(),
        Scope::App { app, .. } => format!("by app {app}"),
    }
}

impl Inner {
    pub(crate) fn recall_or_off(&self) -> Result<&Arc<Recall>, HostError> {
        self.recall()
            .ok_or_else(|| refused("memory.off", "This host keeps no memory."))
    }

    pub(crate) fn reach(&self, caller: &Caller) -> Result<Reach, HostError> {
        let (app, kind) = match &caller.scope {
            Scope::Shell => {
                return Ok(Reach {
                    read: Vec::new(),
                    write: Vec::new(),
                    agents_of: None,
                    shell: true,
                })
            }
            Scope::App { app, kind } => (app, kind),
        };
        let grant = self
            .deps
            .scopes
            .memory_grant(app)
            .ok_or_else(|| refused("memory.off", "Memory is off for this app."))?;
        let (mut read, mut write) = (Vec::new(), Vec::new());
        if *kind != AppKind::View && grant.user != UserMemory::None {
            read.push(Place::user());
            if grant.user == UserMemory::ReadWrite {
                write.push(Place::user());
            }
        }
        if grant.app {
            read.push(Place::app(app.as_str(), None));
            write.push(Place::app(app.as_str(), None));
        }
        Ok(Reach {
            read,
            write,
            agents_of: grant.app.then(|| app.clone()),
            shell: false,
        })
    }

    /// The place a call names: its scope, and for app and agent scope
    /// whose (the caller itself, for an app) and which agent.
    pub(crate) fn place(
        caller: &Caller,
        scope: &MemoryScope,
        app: Option<&AppId>,
        agent: Option<&PresetId>,
        container: Option<&str>,
    ) -> Result<Place, HostError> {
        let owner = match &caller.scope {
            Scope::App { app, .. } => Some(app.clone()),
            Scope::Shell => app.cloned(),
        };
        let need = || {
            refused(
                harness_policy::memory::codes::INPUT,
                "Name the app this memory is for.",
            )
        };
        let agent_needed = || {
            refused(
                harness_policy::memory::codes::INPUT,
                "Name the agent this memory is for.",
            )
        };
        match scope {
            MemoryScope::User => Ok(Place::user()),
            MemoryScope::App => Ok(Place::app(owner.ok_or_else(need)?.as_str(), container)),
            MemoryScope::Agent => {
                let owner = owner.ok_or_else(need)?;
                let agent = agent.ok_or_else(agent_needed)?;
                Ok(Place::agent_of(owner.as_str(), agent.as_str()))
            }
            _ => Err(refused(
                harness_policy::memory::codes::INPUT,
                "The scope is user, app or agent.",
            )),
        }
    }

    /// The memory `id` names, when the caller reaches it.
    pub(crate) async fn reached(
        &self,
        reach: &Reach,
        id: &MemoryId,
    ) -> Result<Vec<Memory>, HostError> {
        let kept = self.recall_or_off()?.store().revisions(id).await;
        match kept.last() {
            Some(m) if reach.reads(&m.place) => Ok(kept),
            _ => Err(HostError::NotFound),
        }
    }

    /// The memory `id` names, when the caller may change it.
    pub(crate) async fn changeable(
        &self,
        reach: &Reach,
        id: &MemoryId,
    ) -> Result<Memory, HostError> {
        let current = self
            .reached(reach, id)
            .await?
            .pop()
            .ok_or(HostError::NotFound)?;
        if !reach.writes(&current.place) {
            return Err(refused(
                "memory.scope",
                "This app may not change that memory.",
            ));
        }
        Ok(current)
    }

    /// Pin or unpin `id` when `reach` may change it.
    pub(crate) async fn pin_within(
        &self,
        caller: &Caller,
        reach: &Reach,
        id: &MemoryId,
        pinned: bool,
    ) -> Result<(), HostError> {
        let current = self.changeable(reach, id).await?;
        let store = self.recall_or_off()?.store().clone();
        store.pin(id, pinned).await.map_err(memory_error)?;
        let op = if pinned { "pinned" } else { "unpinned" };
        self.audit_memory(caller, op, &current.reference, &current.place.scope);
        Ok(())
    }

    /// Forget `id` with every revision when `reach` may change it.
    pub(crate) async fn forget_within(
        &self,
        caller: &Caller,
        reach: &Reach,
        id: &MemoryId,
    ) -> Result<MemoryRef, HostError> {
        let current = self.changeable(reach, id).await?;
        let store = self.recall_or_off()?.store().clone();
        let gone = store.delete(id).await.map_err(memory_error)?;
        self.audit_memory(caller, "deleted", &gone, &current.place.scope);
        Ok(gone)
    }

    pub(crate) fn audit_memory(
        &self,
        caller: &Caller,
        op: &str,
        r: &MemoryRef,
        scope: &MemoryScope,
    ) {
        let scope = format!("{scope:?}").to_lowercase();
        let detail = format!(
            "{op} {} revision {} ({scope}) {}",
            r.id,
            r.revision,
            by(caller)
        );
        lock(&self.state).audit.push(AuditRecord {
            session: SessionId::from(""),
            app: caller.owner(),
            seq: 0,
            at: self.now(),
            kind: "memory".into(),
            call: None,
            detail,
        });
    }
}

impl Host {
    /// The memories the caller reaches: the latest revision of each,
    /// oldest memory first (or, with `text`, the most recent first).
    pub fn memory_list(&self, caller: &Caller, query: MemoryQuery) -> Fut<'_, Vec<Memory>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let store = me.recall_or_off()?.store().clone();
            let reach = me.reach(&caller)?;
            let places: Vec<Place> = if reach.shell {
                let mut scopes = match &query.scope {
                    Some(s) => vec![s.clone()],
                    None if query.app.is_some() => vec![MemoryScope::User, MemoryScope::App],
                    None => vec![MemoryScope::User],
                };
                if query.scope.is_none() && query.agent.is_some() {
                    scopes.push(MemoryScope::Agent);
                }
                let mut out = Vec::new();
                for s in &scopes {
                    let (app, agent) = (query.app.as_ref(), query.agent.as_ref());
                    let container = query.container.as_deref();
                    out.push(Inner::place(&caller, s, app, agent, container)?);
                }
                out
            } else {
                let narrow = |p: &Place| {
                    let scope_ok = query.scope.as_ref().is_none_or(|s| *s == p.scope);
                    let container = match (&query.container, p.scope == MemoryScope::App) {
                        (Some(c), true) => Some(c.clone()),
                        _ => None,
                    };
                    scope_ok.then(|| Place {
                        container,
                        ..p.clone()
                    })
                };
                let mut places: Vec<Place> = reach.read.iter().filter_map(narrow).collect();
                let agent = query.agent.as_ref().filter(|_| reach.agents_of.is_some());
                if let Some(agent) = agent {
                    let at = Inner::place(&caller, &MemoryScope::Agent, None, Some(agent), None)?;
                    if query
                        .scope
                        .as_ref()
                        .is_none_or(|s| *s == MemoryScope::Agent)
                    {
                        places.push(at);
                    }
                }
                places
            };
            Ok(match &query.text {
                Some(words) => store.search(words, &places, usize::MAX).await,
                None => {
                    let mut all = Vec::new();
                    for p in &places {
                        all.extend(store.list(p).await);
                    }
                    all
                }
            })
        })
    }

    /// The kept revisions of a memory the caller reaches, oldest first.
    pub fn memory_get(&self, caller: &Caller, id: &MemoryId) -> Fut<'_, Vec<Memory>> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let reach = me.reach(&caller)?;
            me.reached(&reach, &id).await
        })
    }

    /// Save a memory the person wrote, or a new revision of one, by
    /// [`Inner::person_write`]. Text already kept writes nothing and
    /// answers the kept entry.
    pub fn memory_put(&self, caller: &Caller, put: MemoryPut) -> Fut<'_, Saved> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let recall = me.recall_or_off()?.clone();
            let reach = me.reach(&caller)?;
            let place = Inner::place(
                &caller,
                &put.scope,
                put.app.as_ref(),
                put.agent.as_ref(),
                put.container.as_deref(),
            )?;
            if !reach.writes(&place) {
                return Err(refused(
                    "memory.scope",
                    "This app may not write that memory.",
                ));
            }
            if let Some(id) = &put.id {
                me.changeable(&reach, id).await?;
            }
            let wrote = me
                .person_write(&recall, place, &put.text, put.kind, put.id)
                .await
                .map_err(|r| refused(r.code, &r.text))?;
            let (op, memory) = match wrote {
                Wrote::Saved { memory, .. } => (MemoryOp::Created, memory),
                Wrote::Revised(memory) => (MemoryOp::Revised, memory),
                Wrote::Already(id) => {
                    // Nothing was written: the kept entry, as it was.
                    let kept = recall.store().revisions(&id).await.pop();
                    let memory = kept.ok_or(HostError::NotFound)?;
                    let op = match memory.reference.revision {
                        1 => MemoryOp::Created,
                        _ => MemoryOp::Revised,
                    };
                    return Ok(Saved { op, memory });
                }
            };
            let word = format!("{op:?}").to_lowercase();
            me.audit_memory(&caller, &word, &memory.reference, &memory.place.scope);
            Ok(Saved { op, memory })
        })
    }

    /// Pin a memory the caller may change, or unpin it.
    pub fn memory_pin(&self, caller: &Caller, id: &MemoryId, pinned: bool) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let reach = me.reach(&caller)?;
            me.pin_within(&caller, &reach, &id, pinned).await
        })
    }

    /// Forget a memory the caller may change, with every revision.
    /// Returns the revision that was current.
    pub fn memory_forget(&self, caller: &Caller, id: &MemoryId) -> Fut<'_, MemoryRef> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let reach = me.reach(&caller)?;
            me.forget_within(&caller, &reach, &id).await
        })
    }

    /// Forget every memory of one scope (for app scope, of `app`; for
    /// agent scope, of `app`'s `agent`), the shell only. Returns how many
    /// were forgotten.
    pub fn memory_reset(
        &self,
        caller: &Caller,
        scope: MemoryScope,
        app: Option<AppId>,
        agent: Option<PresetId>,
    ) -> Fut<'_, usize> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            if caller.scope != Scope::Shell {
                return Err(HostError::Unauthorized);
            }
            let store = me.recall_or_off()?.store().clone();
            let place = Inner::place(&caller, &scope, app.as_ref(), agent.as_ref(), None)?;
            let all = store.list(&place).await;
            for m in &all {
                let gone = store.delete(&m.reference.id).await.map_err(memory_error)?;
                me.audit_memory(&caller, "deleted", &gone, &m.place.scope);
            }
            Ok(all.len())
        })
    }
}
