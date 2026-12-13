// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host's memory calls, for the person's memory page (the shell) and
//! for apps: list, get, put, pin, forget and reset. These are what the
//! SDK's memory interface calls; the model's tools are
//! [`crate::memory_tools`].
//!
//! The shell reaches every memory. An app reaches its own app memory and,
//! with the grant, the user's (a View never the user's); another app's ids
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
use harness_core::*;
use harness_memory::{Memory, MemoryError, MemoryKind, Origin, Place, Saved, Write};
use harness_policy::memory::check_never_store;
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
    /// For the shell: the app or agent, for app or agent scope.
    pub app: Option<AppId>,
    /// A container of the app's memory.
    pub container: Option<String>,
}

fn memory_error(e: MemoryError) -> HostError {
    if e.code == harness_memory::errors::NOT_FOUND {
        return HostError::NotFound;
    }
    HostError::Memory {
        code: e.code.into(),
        message: e.message,
    }
}

fn refused(code: &str, message: &str) -> HostError {
    HostError::Memory {
        code: code.into(),
        message: message.into(),
    }
}

/// Where a caller reads and writes.
struct Reach {
    read: Vec<Place>,
    write: Vec<Place>,
    shell: bool,
}

impl Reach {
    fn reads(&self, p: &Place) -> bool {
        self.shell || self.read.iter().any(|r| r.holds(p))
    }
    fn writes(&self, p: &Place) -> bool {
        self.shell || self.write.iter().any(|w| w.holds(p))
    }
}

impl Inner {
    fn recall_or_off(&self) -> Result<&Arc<Recall>, HostError> {
        self.recall()
            .ok_or_else(|| refused("memory.off", "This host keeps no memory."))
    }

    fn reach(&self, caller: &Caller) -> Result<Reach, HostError> {
        let (app, kind) = match &caller.scope {
            Scope::Shell => {
                return Ok(Reach {
                    read: Vec::new(),
                    write: Vec::new(),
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
            shell: false,
        })
    }

    /// The place a call names: its scope, and for app and agent scope
    /// whose (the caller itself, for an app).
    fn place(
        caller: &Caller,
        scope: &MemoryScope,
        app: Option<&AppId>,
        container: Option<&str>,
    ) -> Result<Place, HostError> {
        let owner = match &caller.scope {
            Scope::App { app, .. } => Some(app.clone()),
            Scope::Shell => app.cloned(),
        };
        let need = || refused("memory.input", "Name the app or agent this memory is for.");
        match scope {
            MemoryScope::User => Ok(Place::user()),
            MemoryScope::App => Ok(Place::app(owner.ok_or_else(need)?.as_str(), container)),
            MemoryScope::Agent => Ok(Place::agent(owner.ok_or_else(need)?.as_str())),
            _ => Err(refused("memory.input", "The scope is user, app or agent.")),
        }
    }

    /// The memory `id` names, when the caller reaches it.
    async fn reached(&self, reach: &Reach, id: &MemoryId) -> Result<Vec<Memory>, HostError> {
        let kept = self.recall_or_off()?.store().revisions(id).await;
        match kept.last() {
            Some(m) if reach.reads(&m.place) => Ok(kept),
            _ => Err(HostError::NotFound),
        }
    }

    /// The memory `id` names, when the caller may change it.
    async fn changeable(&self, reach: &Reach, id: &MemoryId) -> Result<Memory, HostError> {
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

    fn audit_memory(&self, caller: &Caller, op: &str, r: &MemoryRef, scope: &MemoryScope) {
        let scope = format!("{scope:?}").to_lowercase();
        let detail = format!(
            "{op} {} revision {} ({scope}) by the person",
            r.id, r.revision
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
                let scopes = match &query.scope {
                    Some(s) => vec![s.clone()],
                    None if query.app.is_some() => vec![MemoryScope::User, MemoryScope::App],
                    None => vec![MemoryScope::User],
                };
                let mut out = Vec::new();
                for s in &scopes {
                    let app = query.app.as_ref();
                    out.push(Inner::place(&caller, s, app, query.container.as_deref())?);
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
                reach.read.iter().filter_map(narrow).collect()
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

    /// Save a memory the person wrote, or a new revision of one.
    pub fn memory_put(&self, caller: &Caller, put: MemoryPut) -> Fut<'_, Saved> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let recall = me.recall_or_off()?.clone();
            let reach = me.reach(&caller)?;
            let place = Inner::place(
                &caller,
                &put.scope,
                put.app.as_ref(),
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
            check_never_store(&put.text).map_err(|r| refused(r.code, &r.message))?;
            let sensitive = recall.classifier().classify(&put.text).await.is_some();
            let write = Write {
                place,
                text: put.text,
                kind: put.kind,
                replaces: put.id,
                sensitive,
                origin: Origin::Person,
                source: None,
                at: me.now(),
            };
            let saved = recall.store().save(write).await.map_err(memory_error)?;
            let op = format!("{:?}", saved.op).to_lowercase();
            let m = &saved.memory;
            me.audit_memory(&caller, &op, &m.reference, &m.place.scope);
            Ok(saved)
        })
    }

    /// Pin a memory the caller may change, or unpin it.
    pub fn memory_pin(&self, caller: &Caller, id: &MemoryId, pinned: bool) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let reach = me.reach(&caller)?;
            me.changeable(&reach, &id).await?;
            let store = me.recall_or_off()?.store().clone();
            store.pin(&id, pinned).await.map_err(memory_error)
        })
    }

    /// Forget a memory the caller may change, with every revision.
    /// Returns the revision that was current.
    pub fn memory_forget(&self, caller: &Caller, id: &MemoryId) -> Fut<'_, MemoryRef> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let reach = me.reach(&caller)?;
            let current = me.changeable(&reach, &id).await?;
            let store = me.recall_or_off()?.store().clone();
            let gone = store.delete(&id).await.map_err(memory_error)?;
            me.audit_memory(&caller, "deleted", &gone, &current.place.scope);
            Ok(gone)
        })
    }

    /// Forget every memory of one scope (for app or agent scope, of
    /// `app`), the shell only. Returns how many were forgotten.
    pub fn memory_reset(
        &self,
        caller: &Caller,
        scope: MemoryScope,
        app: Option<AppId>,
    ) -> Fut<'_, usize> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            if caller.scope != Scope::Shell {
                return Err(HostError::Unauthorized);
            }
            let store = me.recall_or_off()?.store().clone();
            let place = Inner::place(&caller, &scope, app.as_ref(), None)?;
            let all = store.list(&place).await;
            for m in &all {
                let gone = store.delete(&m.reference.id).await.map_err(memory_error)?;
                me.audit_memory(&caller, "deleted", &gone, &m.place.scope);
            }
            Ok(all.len())
        })
    }
}
