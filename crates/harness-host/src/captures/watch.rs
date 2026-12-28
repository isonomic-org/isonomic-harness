// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen watch (`docs/kits-senses.md`): a capture of kind
//! `screen_watch` over the source `screen`, started only by the person's
//! own act and shown by the helper's eye mark. The log has its start and
//! its end and nothing between: no glance, no text, no title, no pause.

use super::{failed, granted, unknown};
use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::screen::{no_desktop, owner, sense, Screen};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::capture::{CaptureKind, CaptureStop};
use harness_core::future::BoxFuture;
use harness_core::policy_codes::CAPTURE_NO_INDICATOR;
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::{CaptureInput, CaptureSpec, Input as LoopInput, Output};
use harness_policy::capture::{judge, longest, CaptureRequest};
use harness_senses::watch::{WatchEnd, WatchSink};
use harness_senses::{SenseError, SpeechRole};
use std::sync::{Arc, Weak};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The longest pause, in minutes.
const PAUSE_MAX_MIN: u32 = 60;

/// Hears of a watch that ended by itself: the helper died, the eye mark
/// was lost, or the system permission was withdrawn.
struct Sink(Weak<Inner>);

impl WatchSink for Sink {
    fn ended(&self, session: &SessionId, reason: &str, code: &str, end: WatchEnd) {
        let Some(me) = self.0.upgrade() else { return };
        let (session, code) = (session.clone(), code.to_owned());
        let reason = match reason {
            "revoked" => CaptureStop::Revoked,
            _ => CaptureStop::Failed,
        };
        let task = me.clone();
        me.deps.spawner.spawn(Box::pin(async move {
            let Some(slot) = task.slot(&session) else {
                return;
            };
            let why = "The screen watch ended: the helper could not go on.";
            let error = (!code.is_empty()).then(|| ErrorInfo::new(code, why));
            task.closed_watch(&slot, reason, end, error).await;
        }));
    }
}

/// Whether loading the session sealed a screen watch its log left open.
pub(crate) fn sealed_watch(slot: &Slot, outs: &[Output]) -> bool {
    let lp = lock(&slot.lp);
    let watch = |c: &CaptureId| {
        let mut own = lp.events().iter().filter(|e| e.session == slot.id);
        own.any(|e| match &e.event {
            Event::CaptureStart(s) => s.capture == *c && s.kind == CaptureKind::ScreenWatch,
            _ => false,
        })
    };
    outs.iter().any(|o| match o {
        Output::Event(e) => matches!(&e.event, Event::CaptureEnd(c) if watch(&c.capture)),
        _ => false,
    })
}

impl Inner {
    fn screen_or(&self) -> Result<&Arc<Screen>, HostError> {
        self.screen.as_ref().ok_or_else(no_desktop)
    }

    /// The capture id the loop gives the next capture of the session.
    fn next_capture(slot: &Slot) -> CaptureId {
        let lp = lock(&slot.lp);
        let own = lp.events().iter().filter(|e| e.session == slot.id);
        let n = own
            .filter(|e| matches!(e.event, Event::CaptureStart(_)))
            .count();
        CaptureId::new(format!("cap_{:04}", n + 1))
    }

    /// Start a screen watch: the person's act, the screen grant and the
    /// preset decide, then the helper must show its eye mark, and only
    /// then the log says it started.
    pub(super) async fn start_watch(
        self: &Arc<Self>,
        caller: &Caller,
        slot: &Arc<Slot>,
        spec: CaptureSpec,
        token: Option<UserActionToken>,
    ) -> Result<CaptureId, HostError> {
        let settings = &slot.cfg.preset.capture;
        let request = CaptureRequest {
            caller: &caller.scope,
            owner: &slot.app,
            class: &slot.cfg.preset.class,
            allowed: &settings.kinds,
            kind: &spec.kind,
            sources: &spec.sources,
        };
        let target = Target::Capture {
            kind: spec.kind.clone(),
            sources: spec.sources.clone(),
        };
        let person = || {
            let scopes = &self.deps.scopes;
            token.is_some_and(|t| scopes.verify_action(caller, &t, &slot.id, &target))
        };
        let grant = |kind: &ScopeKind, id: &str| granted(self, slot, kind, id);
        judge(&request, grant, false, person).map_err(|why| match why.code() {
            Some(code) => failed(SenseError::new(code, why.message())),
            None => HostError::MissingUserAction,
        })?;
        let screen = self.screen_or()?;
        if lock(&screen.watches).contains_key(&slot.id) {
            let why = "A screen watch already runs in this session.";
            return Err(failed(SenseError::new(errors::CAPTURE_BUSY, why)));
        }
        let most = u64::from(settings.screen_watch_max) * 1_000;
        let max_ms = longest(&spec.kind)
            .min(most)
            .min(settings.max_ms.unwrap_or(u64::MAX));
        let id = Self::next_capture(slot);
        let sink = Arc::new(Sink(Arc::downgrade(self)));
        let turn = screen.turn(&slot.id).await;
        let watched = screen.desktop.watch(&slot.id, &id, sink).await;
        drop(turn);
        watched.map_err(|e| match e.code {
            errors::SENSES_UNAVAILABLE => HostError::Capture {
                code: CAPTURE_NO_INDICATOR.into(),
                message: "The screen helper cannot show that it is watching.".into(),
            },
            _ => sense(e),
        })?;
        lock(&screen.watches).insert(slot.id.clone(), id.clone());
        let start = CaptureInput::Start {
            spec,
            role: SpeechRole::Accurate,
            max_ms,
            by: caller.decider(),
        };
        let outs = self.apply(slot, LoopInput::Capture(start)).await;
        let started = outs.iter().find_map(|o| match o {
            Output::Event(e) => match &e.event {
                Event::CaptureStart(c) => Some(c.capture.clone()),
                _ => None,
            },
            _ => None,
        });
        let Some(started) = started else {
            // The session took no more input: the watch must not run.
            lock(&screen.watches).remove(&slot.id);
            let _ = screen.desktop.unwatch(&slot.id).await;
            return Err(HostError::SessionFailed);
        };
        lock(&screen.watches).insert(slot.id.clone(), started.clone());
        Ok(started)
    }

    /// The loop let go of a capture: when it is the session's watch, end
    /// it at the desktop and, unless the loop already ended it, say what
    /// it counted. False for any other capture.
    pub(super) fn let_go_watch(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: &CaptureId,
        cancel: bool,
    ) -> bool {
        let Some(screen) = self.screen.clone() else {
            return false;
        };
        if lock(&screen.watches).get(&slot.id) != Some(capture) {
            return false;
        }
        let (me, slot) = (self.clone(), slot.clone());
        self.deps.spawner.spawn(Box::pin(async move {
            match cancel {
                // The loop wrote its end already.
                true => drop(me.end_at_desktop(&screen, &slot).await),
                // It keeps the reason it stopped for (the person, a limit).
                false => me.end_watch(&slot, CaptureStop::Stopped).await,
            }
        }));
        true
    }

    /// End the desktop's watch of the session, once; what it counted.
    async fn end_at_desktop(&self, screen: &Screen, slot: &Slot) -> Option<(CaptureId, WatchEnd)> {
        let capture = lock(&screen.watches).remove(&slot.id)?;
        let turn = screen.turn(&slot.id).await;
        let end = screen.desktop.unwatch(&slot.id).await.unwrap_or_default();
        drop(turn);
        Some((capture, end))
    }

    /// End the session's watch, if one runs, with `reason`: the desktop
    /// first, then its `capture.end`. A purge and an archive call it
    /// before anything else goes, with `cancelled`.
    pub(crate) async fn end_watch(self: &Arc<Self>, slot: &Arc<Slot>, reason: CaptureStop) {
        let Some(screen) = self.screen.clone() else {
            return;
        };
        screen.forget(std::slice::from_ref(&slot.id));
        if let Some((capture, end)) = self.end_at_desktop(&screen, slot).await {
            self.watched(slot, capture, reason, end, None).await;
        }
    }

    /// The session's watch goes on only while its screen grant stands:
    /// once the host sees it withdrawn the watch ends as `revoked`, at the
    /// desktop first, which drops its ring.
    pub(crate) async fn watch_granted(self: &Arc<Self>, slot: &Arc<Slot>) {
        let Some(screen) = &self.screen else { return };
        let watching = lock(&screen.watches).contains_key(&slot.id);
        if watching && !granted(self, slot, &ScopeKind::Screen, "apps") {
            self.end_watch(slot, CaptureStop::Revoked).await;
        }
    }

    /// A load sealed the session's open watch: the desktop, which may have
    /// outlived the host, stops it too and drops its ring.
    pub(crate) async fn unwatch_sealed(&self, slot: &Slot) {
        let Some(screen) = &self.screen else { return };
        if !lock(&screen.watches).contains_key(&slot.id) {
            let turn = screen.turn(&slot.id).await;
            let _ = screen.desktop.unwatch(&slot.id).await;
            drop(turn);
        }
    }

    /// The desktop ended the watch by itself.
    async fn closed_watch(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        reason: CaptureStop,
        end: WatchEnd,
        error: Option<ErrorInfo>,
    ) {
        let Some(screen) = self.screen.clone() else {
            return;
        };
        let capture = lock(&screen.watches).remove(&slot.id);
        if let Some(capture) = capture {
            self.watched(slot, capture, reason, end, error).await;
        }
    }

    async fn watched(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: CaptureId,
        reason: CaptureStop,
        end: WatchEnd,
        error: Option<ErrorInfo>,
    ) {
        let input = CaptureInput::Watched {
            capture,
            reason,
            glances: end.glances,
            paused_ms: end.paused_ms,
            error,
        };
        self.apply(slot, LoopInput::Capture(input)).await;
    }

    /// The session's own watch, for its owner.
    async fn own_watch(
        self: &Arc<Self>,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
    ) -> Result<(Arc<Slot>, Arc<Screen>), HostError> {
        let slot = self.load(caller, session).await?;
        if !owner(caller, &slot) {
            let why = "This app may not change this screen watch.";
            return Err(failed(SenseError::new(errors::CAPTURE_CALLER, why)));
        }
        let screen = self.screen_or()?.clone();
        if lock(&screen.watches).get(&slot.id) != Some(capture) {
            return Err(unknown());
        }
        Ok((slot, screen))
    }
}

impl Host {
    /// Pause a screen watch for 1 to 60 minutes (default 60): no glance,
    /// its kept glances dropped, the eye mark paused. Returns when the
    /// pause ends. For the session's owner; needs no token.
    pub fn pause_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
        minutes: Option<u32>,
    ) -> Fut<'_, Millis> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        Box::pin(async move {
            let minutes = minutes.unwrap_or(PAUSE_MAX_MIN);
            if !(1..=PAUSE_MAX_MIN).contains(&minutes) {
                return Err(HostError::InvalidInput("minutes: 1 to 60".into()));
            }
            let (slot, screen) = me.own_watch(&caller, &session, &capture).await?;
            let until = me.now() + u64::from(minutes) * 60_000;
            let turn = screen.turn(&slot.id).await;
            let paused = screen.desktop.pause_watch(&slot.id, until).await;
            drop(turn);
            paused.map_err(sense)?;
            let pause = CaptureInput::Paused {
                capture,
                until: Some(until),
            };
            me.apply(&slot, LoopInput::Capture(pause)).await;
            Ok(until)
        })
    }

    /// End a screen watch's pause early. For the session's owner only;
    /// another caller is `capture.caller`.
    pub fn resume_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
    ) -> Fut<'_, ()> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        Box::pin(async move {
            let (slot, screen) = me.own_watch(&caller, &session, &capture).await?;
            let turn = screen.turn(&slot.id).await;
            let resumed = screen.desktop.resume_watch(&slot.id).await;
            drop(turn);
            resumed.map_err(sense)?;
            let resume = CaptureInput::Paused {
                capture,
                until: None,
            };
            me.apply(&slot, LoopInput::Capture(resume)).await;
            Ok(())
        })
    }
}
