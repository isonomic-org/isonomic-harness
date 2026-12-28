// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures (`docs/captures.md`): who may start one, the task that feeds
//! what it hears to the session's loop, and the typing of a dictation. The
//! loop decides what happens; this module asks the engine's listener and
//! sink for it.

use crate::exec::{lock, CatchUnwind};
use crate::host::{Host, Inner, Slot};
use crate::traits::CancelToken;
use crate::types::*;
use crate::user_actions::Target;
use harness_core::capture::CaptureKind;
use harness_core::future::BoxFuture;
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::{
    CaptureInfo, CaptureInput, CapturePhase, CaptureSpec, Input as LoopInput, Output,
};
use harness_policy::capture::{judge, longest, needs, CaptureRequest};
use harness_senses::capture::{indicator_key, Indicator, IndicatorKey};
use harness_senses::listener::partials_allowed;
use harness_senses::{Focus, Listener, SenseError, SenseResult, SensesKit, TextSink};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

mod check;
mod control;
mod listening;
mod orphans;
mod start;
mod watch;

pub use control::StopInput;
use listening::{listening, Reply};
pub(crate) use orphans::sealed;
pub(crate) use watch::Gate;

/// How long a start waits to learn what has the keyboard.
const FOCUS_AT_START_MS: u64 = 2_000;

/// The senses kit's parts, and whether a capture has the listener.
pub(crate) struct Senses {
    listener: Arc<dyn Listener>,
    sink: Option<Arc<dyn TextSink>>,
    indicator: Option<Arc<dyn Indicator>>,
    taken: AtomicBool,
    /// Captures a restart left with the listener or the mark.
    orphans: Mutex<BTreeSet<(SessionId, CaptureId)>>,
}

impl Senses {
    /// The senses of the first senses kit among `kits`.
    pub(crate) fn find(kits: &[Arc<dyn harness_tools::Kit>]) -> Option<Arc<Self>> {
        let kit = kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<SensesKit>())?;
        Some(Arc::new(Senses {
            listener: kit.listener().clone(),
            sink: kit.sink().cloned(),
            indicator: kit.indicator().cloned(),
            taken: AtomicBool::new(false),
            orphans: Mutex::default(),
        }))
    }

    /// A capture has the listener, or is about to.
    pub(crate) fn hearing(&self) -> bool {
        self.taken.load(SeqCst) || self.listener.busy().is_some()
    }

    /// Take the listener for one capture, from before it is asked until its
    /// stream is gone; `None` while another has it.
    fn take(self: &Arc<Self>) -> Option<Hold> {
        let free = !self.taken.swap(true, SeqCst);
        free.then(|| Hold(self.clone()))
    }
}

/// The right to listen.
struct Hold(Arc<Senses>);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.taken.store(false, SeqCst);
    }
}

/// No senses kit: nothing listens.
fn off() -> SenseError {
    unavailable("Recording is not available.")
}

fn unavailable(message: &str) -> SenseError {
    SenseError::new(errors::SENSES_UNAVAILABLE, message)
}

fn failed(e: SenseError) -> HostError {
    HostError::Capture {
        code: e.code.into(),
        message: e.message,
    }
}

fn unknown() -> HostError {
    let gone = SenseError::new(errors::CAPTURE_UNKNOWN, "No such recording is running.");
    failed(gone)
}

/// The app's own permission for each of `scopes` stands, without asking.
pub(crate) fn granted(inner: &Inner, slot: &Slot, kind: &ScopeKind, id: &str) -> bool {
    let Some(grants) = &inner.deps.grants else {
        return false;
    };
    let Some(effect) = access::grant_effect(Some(kind), &[]) else {
        return false;
    };
    grants.check(&slot.app, &slot.id, &effect, &scope_of(kind, id)) == access::GrantAnswer::Allow
}

/// How often the app's grant on the scope was revoked, as the engine
/// counts; 0 with no grants.
pub(crate) fn revokes(inner: &Inner, slot: &Slot, kind: &ScopeKind, id: &str) -> u64 {
    let grants = inner.deps.grants.as_ref();
    grants.map_or(0, |g| g.revoked(&slot.app, &scope_of(kind, id)))
}

fn scope_of(kind: &ScopeKind, id: &str) -> access::Scope {
    access::Scope {
        kind: kind.clone(),
        id: id.into(),
        label: id.into(),
    }
}

impl Inner {
    /// A dictation starts only where it could type, and never while a
    /// password field has the keyboard: what is said then may be the
    /// password.
    async fn can_type(&self, senses: &Senses) -> SenseResult<()> {
        let sink = senses.sink.as_ref();
        let sink = sink.ok_or_else(|| unavailable("Typing into other apps is not available."))?;
        let sink = sink.clone();
        let asked = CatchUnwind(Box::pin(async move { sink.focus().await }));
        let at = self.within(FOCUS_AT_START_MS, asked).await;
        let at = at.ok_or_else(|| unavailable("Typing did not answer."))?;
        match at.map_err(|_| unavailable("Typing failed."))?? {
            Focus { secure: true, .. } => Err(SenseError::new(
                errors::TYPING_SECURE_FIELD,
                "This is a password field.",
            )),
            _ => Ok(()),
        }
    }

    async fn start_capture(
        self: &Arc<Self>,
        caller: &Caller,
        slot: &Arc<Slot>,
        spec: CaptureSpec,
        token: Option<UserActionToken>,
    ) -> Result<CaptureId, HostError> {
        if spec.kind == CaptureKind::ScreenWatch {
            return self.start_watch(caller, slot, spec, token).await;
        }
        let senses = self.senses.as_ref();
        let senses = senses.ok_or_else(|| failed(off()))?;
        let (spec, vocabulary_cut) = check::check(spec)?;
        let mark = senses.indicator.clone();
        let mark =
            mark.ok_or_else(|| failed(unavailable("The recording mark cannot be shown.")))?;
        let status = senses.listener.status();
        start::allowed(&spec, &status).map_err(failed)?;
        let roles = senses.listener.roles();
        let settings = &slot.cfg.preset.capture;
        let chosen = start::role(&spec, &settings.roles, &roles).map_err(failed)?;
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
        let busy = senses.hearing();
        judge(&request, grant, busy, person).map_err(|why| match why.code() {
            Some(code) => failed(SenseError::new(code, why.message())),
            None => HostError::MissingUserAction,
        })?;
        let hold = senses.take().ok_or_else(|| {
            let why = "Another recording is running.";
            failed(SenseError::new(errors::CAPTURE_BUSY, why))
        })?;
        if spec.kind == CaptureKind::Dictation {
            self.can_type(senses).await.map_err(failed)?;
        }
        let max_ms = longest(&spec.kind).min(settings.max_ms.unwrap_or(u64::MAX));
        let partials = {
            let model = &slot.cfg.preset.model.id;
            let caps = self.deps.model.caps(model);
            let offer = harness_core::offer::offer(slot.cfg.profile.as_ref(), model, caps.tools);
            let info = roles.iter().find(|r| r.role == chosen.role);
            info.is_some_and(|r| partials_allowed(settings.partials, offer.partials, r))
        };
        let role = chosen.role;
        let (mut listen, opened) =
            start::listen_spec(&slot.id, &spec, (chosen, partials), settings, &status);
        let opened = harness_loop::Opened {
            vocabulary_cut,
            ..opened
        };
        let key = indicator_key(&spec.sources, false);
        // The log says that a capture started before anything listens.
        let start = CaptureInput::Start {
            spec,
            role,
            max_ms,
            by: caller.decider(),
            opened,
        };
        if self.closed(slot) {
            return Err(failed(closed()));
        }
        let outs = self.feed(slot, LoopInput::Capture(start));
        let started = outs.iter().find_map(|o| match o {
            Output::Event(e) => match &e.event {
                Event::CaptureStart(c) => Some((c.capture.clone(), e.seq)),
                _ => None,
            },
            _ => None,
        });
        let (id, seq) = started.ok_or(HostError::SessionFailed)?;
        listen.capture = id.clone();
        // Nothing listens unseen: a mark that cannot be shown ends it.
        if let Err(e) = mark.set(&slot.id, &id, key).await {
            let fail = CaptureInput::Fail {
                capture: id,
                error: e.clone().into(),
            };
            self.apply(slot, LoopInput::Capture(fail)).await;
            return Err(failed(e));
        }
        // Nothing said aloud is heard back: a reading stops first.
        self.hush().await;
        let token = CancelToken::new();
        lock(&slot.captures).insert(id.clone(), token.clone());
        // What closes or ends the session looks for its captures after it
        // said so: one of the two sees the other.
        if self.closed(slot) {
            self.interrupt_captures(slot).await;
        }
        if slot.failed.load(SeqCst) || !lock(&slot.lp).captures().iter().any(|c| c.capture == id) {
            token.cancel();
        }
        let reply = Reply::default();
        // A task of its own: a caller that goes away leaves nothing half
        // started.
        self.deps.spawner.spawn(Box::pin(listening(
            self.clone(),
            slot.clone(),
            (hold, token),
            (listen, seq),
            reply.clone(),
        )));
        reply.wait().await.map_err(failed)?;
        Ok(id)
    }

    /// The loop is done with a capture's listener.
    pub(crate) fn stop_listening(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: CaptureId,
        cancel: bool,
        focus: bool,
    ) {
        if self.let_go_watch(slot, &capture, cancel) {
            return;
        }
        if cancel {
            // The task drops the stream; the listener is told too, and
            // drops what it holds.
            if let Some(token) = lock(&slot.captures).remove(&capture) {
                token.cancel();
                if let Some(senses) = self.senses.clone() {
                    let id = slot.id.clone();
                    self.deps.spawner.spawn(Box::pin(async move {
                        let cancel = async { senses.listener.cancel(&id, &capture).await };
                        let _ = CatchUnwind(Box::pin(cancel)).await;
                    }));
                }
            }
            return;
        }
        let Some(senses) = self.senses.clone() else {
            return;
        };
        let (me, slot) = (self.clone(), slot.clone());
        self.deps.spawner.spawn(Box::pin(async move {
            // Where the text goes is where the person is now: it is read
            // beside the stop, and neither waits for the other.
            if let (true, Some(sink)) = (focus, senses.sink.clone()) {
                let (me, slot, capture) = (me.clone(), slot.clone(), capture.clone());
                me.clone().deps.spawner.spawn(Box::pin(async move {
                    let asked = CatchUnwind(Box::pin(async move { sink.focus().await }));
                    let at = asked
                        .await
                        .unwrap_or_else(|_| Err(unavailable("Typing failed.")));
                    let input = CaptureInput::Focused { capture, at };
                    me.apply(&slot, LoopInput::Capture(input)).await;
                }));
            }
            // One that breaks here never ends its stream: the loop's limit
            // on draining ends the capture.
            let stop = async move { senses.listener.stop(&slot.id, &capture).await };
            let _ = CatchUnwind(Box::pin(stop)).await;
        }));
    }

    /// Nothing starts in the session any more.
    /// Show the mark of a capture as the loop says, or take it away. A
    /// mark that cannot be shown ends the capture: nothing listens unseen.
    pub(crate) fn indicate(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: CaptureId,
        key: Option<IndicatorKey>,
    ) {
        let Some(mark) = self.senses.as_ref().and_then(|s| s.indicator.clone()) else {
            return;
        };
        let (me, s) = (self.clone(), slot.clone());
        self.deps.spawner.spawn(Box::pin(async move {
            let Some(key) = key else {
                return mark.clear(&s.id, &capture).await;
            };
            if let Err(e) = mark.set(&s.id, &capture, key).await {
                let fail = CaptureInput::Fail {
                    capture,
                    error: e.into(),
                };
                me.apply(&s, LoopInput::Capture(fail)).await;
            }
        }));
    }

    fn closed(&self, slot: &Slot) -> bool {
        self.stopping.load(SeqCst) || slot.purged.load(SeqCst) || lock(&slot.meta).archived
    }

    /// Type a dictation's text, and tell the loop what became of it.
    pub(crate) fn deliver(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        capture: CaptureId,
        text: String,
        at: Focus,
    ) {
        let (me, slot) = (self.clone(), slot.clone());
        self.deps.spawner.spawn(Box::pin(async move {
            let result = match me.senses.as_ref().and_then(|s| s.sink.clone()) {
                None => Err(unavailable("Typing into other apps is not available.")),
                Some(_)
                    if !me
                        .capture_of(&slot, &capture)
                        .is_some_and(|c| me.may_go_on(&slot, &c)) =>
                {
                    let why = "A permission of the app was withdrawn.";
                    Err(SenseError::new(errors::CAPTURE_NOT_GRANTED, why))
                }
                Some(sink) => {
                    // The last word before anything is typed: the person
                    // may have thrown it away, or the session failed.
                    let typing = CaptureInput::Typing {
                        capture: capture.clone(),
                    };
                    let outs = me.feed(&slot, LoopInput::Capture(typing));
                    if refused(&outs) || slot.failed.load(SeqCst) {
                        return;
                    }
                    let id = slot.id.clone();
                    let typed = async move { sink.insert(&id, &text, &at).await };
                    let typed = CatchUnwind(Box::pin(typed)).await;
                    typed.unwrap_or_else(|_| {
                        let why = "Typing broke off. Some of the text may be there.";
                        Err(SenseError::new(errors::TYPING_UNFINISHED, why))
                    })
                }
            };
            let input = CaptureInput::Delivered { capture, result };
            me.apply(&slot, LoopInput::Capture(input)).await;
        }));
    }

    /// The permissions of the session's listening captures still stand, or
    /// the capture ends; then the longest times.
    pub(crate) fn tick_captures(self: &Arc<Self>, slot: &Arc<Slot>) {
        let open = lock(&slot.lp).captures();
        if open.is_empty() {
            return;
        }
        for c in open.iter().filter(|c| c.phase != CapturePhase::Inserting) {
            if !self.may_go_on(slot, c) {
                let capture = c.capture.clone();
                self.feed(slot, LoopInput::Capture(CaptureInput::Revoked { capture }));
            }
        }
        let last = slot.last_progress.load(SeqCst);
        self.feed(slot, LoopInput::Tick);
        slot.last_progress.store(last, SeqCst);
    }

    fn capture_of(&self, slot: &Slot, id: &CaptureId) -> Option<CaptureInfo> {
        let open = lock(&slot.lp).captures();
        open.into_iter().find(|c| &c.capture == id)
    }

    fn may_go_on(&self, slot: &Slot, c: &CaptureInfo) -> bool {
        let screen = c.kind != CaptureKind::ScreenWatch || self.watch_stands(slot);
        screen && needs(&c.kind, &c.sources).all(|(kind, id)| granted(self, slot, &kind, id))
    }

    /// End every capture of the session: it is archived, or the engine
    /// stops.
    pub(crate) async fn interrupt_captures(self: &Arc<Self>, slot: &Arc<Slot>) {
        if !lock(&slot.lp).captures().is_empty() {
            self.apply(slot, LoopInput::Capture(CaptureInput::Interrupt))
                .await;
        }
    }
}

fn refused(outs: &[Output]) -> bool {
    outs.iter().any(|o| matches!(o, Output::Refused(_)))
}

fn closed() -> SenseError {
    let why = "The session was closed before the recording began.";
    SenseError::new(errors::CAPTURE_INTERRUPTED, why)
}

impl Host {
    /// Start a capture in a session: a dictation, a spoken message, a
    /// meeting. For the owning first-party app and the shell, with a token
    /// minted as the person asked for exactly this kind and these sources.
    /// Answers once it listens. `HostError::Capture` says why it does not
    /// (`harness_core::senses::errors`); a listener that would not start
    /// leaves a `capture.end` with the same error in the log.
    pub fn start_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        spec: CaptureSpec,
        user_action: Option<UserActionToken>,
    ) -> BoxFuture<'_, Result<CaptureId, HostError>> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &session).await?;
            me.start_capture(&caller, &slot, spec, user_action).await
        })
    }
}
