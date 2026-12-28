// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen watch (`docs/kits-senses.md`): a capture of kind
//! `screen_watch` over the source `screen`, started only by the person's
//! own act and shown by the helper's eye mark. The log has its start and
//! its end and nothing between: no glance, no text, no title, no pause.

use super::{failed, granted, revokes, unknown};
use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::screen::{no_desktop, owner, sense, Screen, Watch};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::capture::CaptureStop;
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::NO_WATCH;
use harness_core::policy_codes::CAPTURE_NO_INDICATOR;
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::{CaptureInput, CaptureSpec, Input as LoopInput, Output};
use harness_policy::capture::{judge, longest, CaptureRequest};
use harness_senses::watch::{RecallGate, WatchEnd, WatchSink, WatchState};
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
        // Read before the grant is: a revoke from here on ends the watch.
        let revoked = revokes(self, slot, &ScopeKind::Screen, "apps");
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
        let watch = |capture: &CaptureId| Watch {
            capture: capture.clone(),
            revoked,
        };
        lock(&screen.watches).insert(slot.id.clone(), watch(&id));
        let start = CaptureInput::Start {
            spec,
            role: SpeechRole::Accurate,
            max_ms,
            by: caller.decider(),
            opened: harness_loop::Opened::default(),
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
            stop_at_desktop(screen, &slot.id).await;
            return Err(HostError::SessionFailed);
        };
        lock(&screen.watches).insert(slot.id.clone(), watch(&started));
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
        if !is_watch(&screen, &slot.id, capture) {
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

    /// End the desktop's watch of the session, once, and drop its held
    /// glance; what it counted.
    async fn end_at_desktop(&self, screen: &Screen, slot: &Slot) -> Option<(CaptureId, WatchEnd)> {
        let watch = lock(&screen.watches).remove(&slot.id)?;
        screen.forget(std::slice::from_ref(&slot.id));
        let end = stop_at_desktop(screen, &slot.id).await;
        Some((watch.capture, end.unwrap_or_default()))
    }

    /// End the session's watch, if one runs, with `reason`: the desktop
    /// first, then its `capture.end`. A purge and an archive call it
    /// before anything else goes, with `cancelled`.
    pub(crate) async fn end_watch(self: &Arc<Self>, slot: &Arc<Slot>, reason: CaptureStop) {
        let Some(screen) = self.screen.clone() else {
            return;
        };
        if let Some((capture, end)) = self.end_at_desktop(&screen, slot).await {
            self.watched(slot, capture, reason, end, None).await;
        }
    }

    /// The session's watch, when the host runs one, stands: its screen
    /// grant stands and was not revoked since the watch started.
    pub(crate) fn watch_stands(&self, slot: &Slot) -> bool {
        let Some(screen) = &self.screen else {
            return true;
        };
        let Some(since) = lock(&screen.watches).get(&slot.id).map(|w| w.revoked) else {
            return true;
        };
        let now = revokes(self, slot, &ScopeKind::Screen, "apps");
        now == since && granted(self, slot, &ScopeKind::Screen, "apps")
    }

    /// The session's watch goes on only while it stands: once the host
    /// sees its grant withdrawn, even if issued again since, the watch
    /// ends as `revoked`, at the desktop first, which drops its ring.
    pub(crate) async fn watch_granted(self: &Arc<Self>, slot: &Arc<Slot>) {
        if !self.watch_stands(slot) {
            self.end_watch(slot, CaptureStop::Revoked).await;
        }
    }

    /// Whether the session's screen may be read from a watch: the host
    /// runs one of its own, which stands, and the desktop runs it. A
    /// watch the desktop runs without the host never counts.
    pub(crate) async fn own_watch_runs(self: &Arc<Self>, slot: &Arc<Slot>) -> bool {
        self.watch_granted(slot).await;
        let Some(screen) = &self.screen else {
            return false;
        };
        let own = lock(&screen.watches).contains_key(&slot.id);
        own && screen.desktop.watch_state(&slot.id).await == WatchState::Running
    }

    /// A session was loaded, or could not be: a watch the desktop runs for
    /// it without the host (left by a crash, or one it would not stop) is
    /// stopped, and its ring dropped.
    pub(crate) async fn unwatch_orphan(&self, id: &SessionId) {
        let Some(screen) = &self.screen else { return };
        if lock(&screen.watches).contains_key(id) {
            return;
        }
        if screen.desktop.watch_state(id).await != WatchState::Off {
            stop_at_desktop(screen, id).await;
        }
    }

    /// Ask the desktop again to stop the watches it would not.
    pub(crate) fn retry_orphans(self: &Arc<Self>) {
        let Some(screen) = &self.screen else { return };
        let ids: Vec<SessionId> = lock(&screen.orphans).iter().cloned().collect();
        for id in ids {
            let me = self.clone();
            self.deps.spawner.spawn(Box::pin(async move {
                me.unwatch_orphan(&id).await;
            }));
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
        let watch = lock(&screen.watches).remove(&slot.id);
        if let Some(watch) = watch {
            self.watched(slot, watch.capture, reason, end, error).await;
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
    /// The session of `capture` when it is a meeting, for its owner.
    async fn meeting_of(
        self: &Arc<Self>,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
    ) -> Result<Option<Arc<Slot>>, HostError> {
        let slot = self.load(caller, session).await?;
        if super::control::is_meeting(&slot, capture).is_none() {
            return Ok(None);
        }
        if !owner(caller, &slot) {
            let why = "This app may not change this recording.";
            return Err(failed(SenseError::new(errors::CAPTURE_CALLER, why)));
        }
        Ok(Some(slot))
    }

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
        if !is_watch(&screen, &slot.id, capture) {
            return Err(unknown());
        }
        Ok((slot, screen))
    }
}

/// Whether `capture` is the session's watch.
fn is_watch(screen: &Screen, id: &SessionId, capture: &CaptureId) -> bool {
    lock(&screen.watches).get(id).map(|w| &w.capture) == Some(capture)
}

/// Stop the desktop's watch of the session; what it counted. One the
/// desktop would not stop is asked again at the next watchdog tick.
async fn stop_at_desktop(screen: &Screen, id: &SessionId) -> Option<WatchEnd> {
    let turn = screen.turn(id).await;
    let stopped = screen.desktop.unwatch(id).await;
    drop(turn);
    let mut orphans = lock(&screen.orphans);
    match stopped {
        Ok(end) => {
            orphans.remove(id);
            Some(end)
        }
        // None ran.
        Err(e) if e.code == NO_WATCH => {
            orphans.remove(id);
            None
        }
        Err(_) => {
            orphans.insert(id.clone());
            None
        }
    }
}

/// `screen_read {ago}` reads a session's ring only through the host's
/// own watch: the check watch mode makes.
pub(crate) struct Gate(pub(crate) Weak<Inner>);

impl RecallGate for Gate {
    fn allows<'a>(&'a self, session: &'a SessionId) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let Some(me) = self.0.upgrade() else {
                return false;
            };
            match me.slot(session) {
                Some(slot) => me.own_watch_runs(&slot).await,
                None => false,
            }
        })
    }
}

impl Host {
    /// Pause a screen watch for 1 to 60 minutes (default 60): no glance,
    /// its kept glances dropped, the eye mark paused. Returns when the
    /// pause ends. A meeting is paused with `None` until it is resumed, or
    /// for at most 30 minutes, and the answer is 0. For the session's
    /// owner; needs no token.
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
            if let Some(slot) = me.meeting_of(&caller, &session, &capture).await? {
                if minutes.is_some() {
                    return Err(HostError::InvalidInput(
                        "minutes: none for a meeting".into(),
                    ));
                }
                return me.pause_meeting(&slot, capture).await;
            }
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

    /// End a screen watch's pause early, or resume a paused meeting with a
    /// token minted as the person asked for it (`Target::Resume`). For the
    /// session's owner only; another caller is `capture.caller`.
    pub fn resume_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
        token: Option<&UserActionToken>,
    ) -> Fut<'_, ()> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        let token = token.cloned();
        Box::pin(async move {
            if let Some(slot) = me.meeting_of(&caller, &session, &capture).await? {
                let open = super::control::is_meeting(&slot, &capture).ok_or_else(unknown)?;
                return me
                    .resume_meeting((&caller, &slot), open, token.as_ref())
                    .await;
            }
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
