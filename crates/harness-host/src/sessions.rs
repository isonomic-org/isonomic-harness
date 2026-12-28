// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Session calls: create, list, open, fork, archive, rename; and loading
//! sessions from the store. Every call checks the caller's scope first;
//! another app's ids answer `NotFound`.

use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::purge::Read;
use crate::titles::{picked, titled};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_log::SessionMeta;
use harness_loop::{Input as LoopInput, Output, Refusal, Session};
use harness_policy::Meter;
use harness_preset::Preset;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

pub(crate) fn summary(m: &SessionMeta, last_seq: Seq) -> SessionSummary {
    SessionSummary {
        id: m.id.clone(),
        app: m.app.clone(),
        class: m.class.clone(),
        preset: m.preset.clone(),
        title: m.title.clone(),
        status: m.status.clone(),
        archived: m.archived,
        forked_from: m.forked_from.clone(),
        created_at: m.created_at,
        updated_at: m.updated_at,
        last_seq,
        model: m.model.clone(),
    }
}

fn last_seq(slot: &Slot) -> Seq {
    let lp = lock(&slot.lp);
    lp.events()
        .iter()
        .rev()
        .find(|e| e.session == slot.id)
        .map_or(0, |e| e.seq)
}

impl Inner {
    pub(crate) fn new_slot(
        &self,
        meta: SessionMeta,
        lp: Session,
        cfg: harness_loop::Config,
        opt_in: bool,
        preset: &Preset,
        from: Option<&SessionId>,
    ) -> Arc<Slot> {
        let now = self.now();
        let result_cap = self.result_cap(&cfg);
        let registry = self.slot_registry(preset, (&meta.app, &meta.id), &cfg);
        let lp = self.gated(lp, &meta.id);
        self.open_kits(&meta.id, from, lp.events(), (preset, &cfg));
        Arc::new(Slot {
            id: meta.id.clone(),
            app: meta.app.clone(),
            meta: Mutex::new(meta),
            lp: Mutex::new(lp),
            cfg,
            location_opt_in: opt_in,
            outbox: Mutex::new(VecDeque::new()),
            flushing: AtomicBool::new(false),
            hub: Default::default(),
            gen: AtomicU64::new(0),
            tokens: Mutex::default(),
            last_progress: AtomicU64::new(now),
            failed: AtomicBool::new(false),
            resealed: AtomicBool::new(false),
            purged: AtomicBool::new(false),
            inject_panic: AtomicBool::new(false),
            inject_hang: AtomicBool::new(false),
            registry: Mutex::new(registry),
            meter: Mutex::new(Meter::start(now)),
            scopes: Mutex::default(),
            result_cap,
            tools: Default::default(),
            calls: Mutex::default(),
            captures: Mutex::default(),
            revisions: Mutex::new(self.revisions()),
            step_bytes: Default::default(),
        })
    }

    pub(crate) fn loop_config(
        &self,
        preset: &Preset,
        (app, session): (&AppId, &SessionId),
        (profile, model): (Option<Profile>, Option<&str>),
        limits: Option<harness_policy::Limits>,
    ) -> harness_loop::Config {
        let mut cfg = self.offered_config(preset, (app, session), (profile, model));
        if let Some(l) = limits {
            cfg.limits = cfg.limits.tighten(&l);
        }
        cfg.shell = self.shell_line(&cfg);
        cfg
    }

    /// A session the caller may see, loading it from the store if needed.
    pub(crate) async fn load(
        self: &Arc<Self>,
        caller: &Caller,
        id: &SessionId,
    ) -> Result<Arc<Slot>, HostError> {
        let slot = match self.slot(id) {
            Some(s) => s,
            None => {
                let read_at = self.purges();
                let row = self.deps.store.get_meta(id).await?;
                let meta = row.ok_or(HostError::NotFound)?;
                if !caller.scope.sees(&meta.app) {
                    return Err(HostError::NotFound);
                }
                let events = self.history(&meta).await?;
                // The log says what the session runs on.
                let (profile, model, limits, components) = crate::start::started(id, &events);
                let limits = limits.map(harness_policy::Limits::from);
                let preset = self.preset_of(&meta.app, &meta.preset).await?;
                let model = harness_loop::picked_model(model.as_deref());
                let cfg = self
                    .model_config(
                        self.loop_config(
                            &preset,
                            (&meta.app, id),
                            (profile, model.as_deref()),
                            limits,
                        ),
                        model.as_deref(),
                    )
                    .with_components(components);
                let mut cfg = self.with_skills(cfg, &meta.app, id).await;
                let level = &mut cfg.preset.policy.policy.autonomy;
                *level =
                    crate::start::loaded_autonomy(id, &events, *level, self.cfg.ceiling.autonomy);
                let off = events
                    .iter()
                    .any(|e| matches!(&e.event, Event::SessionStart(s) if s.memory_off));
                let view = crate::recall::is_view(caller);
                let cfg = self.with_memory(cfg, &meta.app, id, (view, off));
                // The log is the source for the model; a registry row that
                // disagrees (written before the field, or edited) follows it.
                let stale = meta.model != model;
                let meta = SessionMeta { model, ..meta };
                let (used, since) = (crate::watch::used(id, &events), meta.created_at);
                let (lp, outs) = Session::resume(cfg.clone(), id.clone(), events, self.now());
                let (failed, asked) = (lp.failed(), lp.open_questions());
                let slot = self.new_slot(meta.clone(), lp, cfg, false, &preset, None);
                slot.failed.store(failed, SeqCst);
                lock(&slot.outbox).extend(outs);
                let made = slot.clone();
                let slot = self.admit_loaded(slot, &used, (since, read_at))?;
                if Arc::ptr_eq(&slot, &made) {
                    self.still_asked(id, asked);
                }
                // The row is written only once the session is held, where
                // a purge finds it: one that comes meanwhile takes the row.
                if stale && !self.put_row(&slot, &meta).await? {
                    return Err(HostError::NotFound);
                }
                self.flush(&slot).await;
                slot
            }
        };
        if !caller.scope.sees(&slot.app) {
            return Err(HostError::NotFound);
        }
        Ok(slot)
    }

    /// Like `load`, but only the owner app may drive.
    pub(crate) async fn owned(
        self: &Arc<Self>,
        caller: &Caller,
        id: &SessionId,
    ) -> Result<Arc<Slot>, HostError> {
        let slot = self.load(caller, id).await?;
        match &caller.scope {
            Scope::App { app, .. } if app == &slot.app => Ok(slot),
            Scope::App { .. } => Err(HostError::NotFound),
            Scope::Shell => Err(HostError::Unauthorized),
        }
    }
}

/// No turn is open at `seq`.
pub(crate) fn boundary(own: &[&SessionEvent], seq: Seq) -> bool {
    let mut open = 0i64;
    for e in own.iter().filter(|e| e.seq <= seq) {
        match e.event {
            Event::TurnStart(_) => open += 1,
            Event::TurnEnd(_) => open -= 1,
            _ => {}
        }
    }
    open == 0
}

pub(crate) fn refused(outs: &[Output]) -> Option<HostError> {
    outs.iter().find_map(|o| match o {
        Output::Refused(Refusal::SessionFailed) => Some(HostError::SessionFailed),
        Output::Refused(Refusal::ContinueRefused(r)) => Some(HostError::ContinueRefused(r.clone())),
        Output::Refused(Refusal::Busy) => Some(HostError::Busy),
        Output::Refused(Refusal::NothingToCompact) => Some(HostError::NothingToCompact),
        _ => None,
    })
}

impl Host {
    /// Create a session from a preset (the caller's own, or a built-in).
    pub fn create_session(
        &self,
        caller: &Caller,
        preset: &PresetId,
        opts: CreateOptions,
    ) -> Fut<'_, SessionId> {
        self.create_with(caller, preset, None, opts)
    }

    /// `create_session` on `pinned` (a preset, and `removals()` from
    /// before it was read), else the latest.
    pub(crate) fn create_with(
        &self,
        caller: &Caller,
        preset: &PresetId,
        pinned: Option<(StoredPreset, u64)>,
        opts: CreateOptions,
    ) -> Fut<'_, SessionId> {
        let (me, caller, preset) = (self.0.clone(), caller.clone(), preset.clone());
        Box::pin(async move {
            let mut opts = opts;
            opts.title = opts.title.map(titled).transpose()?;
            let owner = caller.owner();
            me.read_presets().await?;
            // The preset is picked no later than `at`: a session is not
            // kept once its app's presets were removed since then.
            let (stored, at) = match pinned {
                Some(found) => found,
                None => {
                    let at = me.removals();
                    let found = me.preset(&owner, &preset, None);
                    (found.ok_or(HostError::NotFound)?, at)
                }
            };
            let p = stored
                .preset
                .ok_or(HostError::InvalidPreset(stored.diagnostics))?;
            if p.class != SessionClass::Interactive {
                return Err(HostError::ClassNotSupported(p.class.clone()));
            }
            let model = picked(opts.model.as_deref())?;
            let components = crate::start::offered(&caller, opts.components)?;
            let id = me.new_id().await?;
            let now = me.now();
            let start = SessionStart {
                memory_off: opts.memory == Some(false),
                outside_frame: me.cfg.start_fields,
                policy: me
                    .cfg
                    .start_fields
                    .then(|| crate::start::policy_of(&p.policy)),
                class: p.class.clone(),
                app: owner.clone(),
                principal: caller.principal.clone(),
                preset: p.reference.clone(),
                parent: None,
                profile: me.profile(),
                model,
                limits: opts.limits.and_then(|l| l.recorded()),
                components,
            };
            let cfg = me.model_config(
                me.loop_config(
                    &p,
                    (&start.app, &id),
                    (start.profile.clone(), start.model.as_deref()),
                    opts.limits,
                ),
                start.model.as_deref(),
            );
            let cfg = cfg.with_components(start.components.clone());
            let cfg = me.with_skills(cfg, &start.app, &id).await;
            let view = crate::recall::is_view(&caller);
            let cfg = me.with_memory(cfg, &start.app, &id, (view, start.memory_off));
            let model = start.model.clone();
            let (lp, outs) = Session::create(cfg.clone(), id.clone(), start, now);
            let meta = SessionMeta {
                id: id.clone(),
                app: owner,
                class: p.class.clone(),
                preset: p.reference.clone(),
                title: None,
                status: Status::Active,
                archived: false,
                forked_from: None,
                created_at: now,
                updated_at: now,
                model,
            };
            let slot = me.new_slot(meta, lp, cfg, opts.location_opt_in, &p, None);
            lock(&slot.outbox).extend(outs);
            let slot = me.admit(&id, slot, Read::Preset(at))?;
            me.flush(&slot).await;
            if let Some(t) = opts.title {
                me.apply(&slot, LoopInput::Rename(t)).await;
            }
            Ok(id)
        })
    }

    /// Registry rows the caller may see.
    pub fn list_sessions(
        &self,
        caller: &Caller,
        filter: SessionFilter,
    ) -> Fut<'_, Page<SessionSummary>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let owner = caller.scope.app().cloned();
            let mut metas = harness_log::all_meta(&*me.deps.store, owner.as_ref()).await?;
            metas.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
            let text = filter.text.as_ref().map(|t| t.to_lowercase());
            let rows: Vec<SessionMeta> = metas
                .into_iter()
                .filter(|m| filter.archived.is_none_or(|a| a == m.archived))
                .filter(|m| filter.preset.as_ref().is_none_or(|p| p == &m.preset.id))
                .filter(|m| {
                    text.as_ref()
                        .is_none_or(|t| m.title.as_deref().unwrap_or("").to_lowercase().contains(t))
                })
                .collect();
            let start: usize = filter
                .cursor
                .as_deref()
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
            let limit = if filter.limit == 0 {
                50
            } else {
                filter.limit as usize
            };
            let items = rows
                .iter()
                .skip(start)
                .take(limit)
                .map(|m| summary(m, me.slot(&m.id).map_or(0, |s| last_seq(&s))))
                .collect();
            let end = start.saturating_add(limit);
            let next = (end < rows.len()).then(|| end.to_string());
            Ok(Page { items, next })
        })
    }

    /// A session's summary and what is pending.
    pub fn open_session(&self, caller: &Caller, id: &SessionId) -> Fut<'_, SessionSnapshot> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &id).await?;
            let meta = lock(&slot.meta).clone();
            let (turn_open, seq) = {
                let lp = lock(&slot.lp);
                let mut open = None;
                for e in lp.events().iter().filter(|e| e.session == id) {
                    match &e.event {
                        Event::TurnStart(_) => open = e.turn.clone(),
                        Event::TurnEnd(_) => open = None,
                        _ => {}
                    }
                }
                (
                    open,
                    lp.events()
                        .iter()
                        .rev()
                        .find(|e| e.session == id)
                        .map_or(0, |e| e.seq),
                )
            };
            let st = lock(&me.state);
            let approvals = st
                .approvals
                .list(None)
                .into_iter()
                .filter(|p| p.session == id)
                .map(|p| p.request.approval)
                .collect();
            let questions = st
                .questions
                .iter()
                .filter(|(s, _)| *s == id)
                .map(|(_, q)| q.clone())
                .collect();
            let awaiting_client = if meta.status == Status::AwaitingClient {
                st.client_calls
                    .iter()
                    .filter(|(s, _)| *s == id)
                    .map(|(_, c)| c.clone())
                    .collect()
            } else {
                Vec::new()
            };
            Ok(SessionSnapshot {
                summary: summary(&meta, seq),
                turn_open,
                approvals,
                questions,
                awaiting_client,
            })
        })
    }

    /// Fork at a turn boundary into an independent session.
    pub fn fork_session(
        &self,
        caller: &Caller,
        id: &SessionId,
        at: ForkPoint,
        reason: ForkReason,
    ) -> Fut<'_, SessionId> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            // A purge that ends while the fork is made takes the fork too.
            let read_at = me.purges();
            let slot = me.owned(&caller, &id).await?;
            let events = lock(&slot.lp).events().to_vec();
            let own: Vec<&SessionEvent> = events.iter().filter(|e| e.session == id).collect();
            let seq = match &at {
                ForkPoint::AfterTurn(t) => own
                    .iter()
                    .find(|e| e.turn.as_ref() == Some(t) && matches!(e.event, Event::TurnEnd(_)))
                    .map(|e| e.seq),
                ForkPoint::BeforeTurn(t) => own
                    .iter()
                    .find(|e| e.turn.as_ref() == Some(t) && matches!(e.event, Event::TurnStart(_)))
                    .map(|e| e.seq - 1)
                    .filter(|s| boundary(&own, *s)),
            }
            .ok_or(HostError::NotAtTurnBoundary)?;
            let end = events
                .iter()
                .position(|e| e.session == id && e.seq == seq)
                .ok_or(HostError::NotAtTurnBoundary)?;
            let prefix = &events[..=end];
            let parent_meta = lock(&slot.meta).clone();
            let start = events
                .iter()
                .find_map(|e| match (&e.event, e.session == id) {
                    (Event::SessionStart(s), true) => Some(s.clone()),
                    _ => None,
                })
                .ok_or(HostError::NotFound)?;
            let child = me.new_id().await?;
            let now = me.now();
            let forked = Forked {
                from: id.clone(),
                at_seq: seq,
                after_turn: match &at {
                    ForkPoint::AfterTurn(t) => Some(t.clone()),
                    ForkPoint::BeforeTurn(_) => None,
                },
                reason,
            };
            let (lp, outs) =
                Session::fork(slot.cfg.clone(), child.clone(), start, prefix, forked, now);
            let meta = SessionMeta {
                id: child.clone(),
                forked_from: Some((id.clone(), seq)),
                created_at: now,
                updated_at: now,
                title: parent_meta.title.clone(),
                ..parent_meta
            };
            me.forked(&id, seq, &child, prefix).await;
            let (cfg, opt_in) = (slot.cfg.clone(), slot.location_opt_in);
            let new = me.new_slot(meta, lp, cfg, opt_in, &slot.cfg.preset, Some(&id));
            lock(&new.outbox).extend(outs);
            let new = me.admit(&child, new, Read::Log(read_at))?;
            me.flush(&new).await;
            Ok(child)
        })
    }

    /// Archive or unarchive. An archived session keeps nothing running:
    /// its processes and the commands its calls wait on are ended.
    pub fn archive_session(&self, caller: &Caller, id: &SessionId, archived: bool) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &id).await?;
            if slot.purged.load(SeqCst) {
                return Err(HostError::NotFound);
            }
            let meta = {
                let mut m = lock(&slot.meta);
                m.archived = archived;
                m.clone()
            };
            // A purge that comes as the row is written takes the row.
            if !me.put_row(&slot, &meta).await? {
                return Err(HostError::NotFound);
            }
            if archived {
                me.interrupt_captures(&slot).await;
                me.end_processes(std::slice::from_ref(&id)).await;
            }
            Ok(())
        })
    }

    /// Rename: a `title` event with source `user`.
    pub fn rename_session(&self, caller: &Caller, id: &SessionId, title: String) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let title = titled(title)?;
            let slot = me.load(&caller, &id).await?;
            me.apply(&slot, LoopInput::Rename(title)).await;
            Ok(())
        })
    }
}
