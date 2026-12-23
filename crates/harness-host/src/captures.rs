// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures (`docs/captures.md`): who may start one, the task that feeds
//! what it hears to the session's loop, and the typing of a dictation. The
//! loop decides what happens; this module asks the engine's listener and
//! sink for it.

use crate::cancel::unless_cancelled;
use crate::exec::{lock, CatchUnwind};
use crate::host::{Host, Inner, Slot};
use crate::traits::CancelToken;
use crate::types::*;
use crate::user_actions::Target;
use harness_core::capture::{CaptureKind, CaptureSource};
use harness_core::future::{next, BoxFuture};
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::{
    CaptureInfo, CaptureInput, CapturePhase, CaptureSpec, Input as LoopInput, Output,
};
use harness_policy::capture::{judge, longest, needs, CaptureRequest};
use harness_senses::transcript::{Source, Term};
use harness_senses::{
    EndReason, Focus, Heard, ListenSpec, Listener, SenseError, SenseResult, SensesKit, SpeechRole,
    TextSink,
};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

/// How long a start waits to learn what has the keyboard.
const FOCUS_AT_START_MS: u64 = 2_000;

/// The senses kit's parts, and whether a capture has the listener.
pub(crate) struct Senses {
    listener: Arc<dyn Listener>,
    sink: Option<Arc<dyn TextSink>>,
    taken: AtomicBool,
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
            taken: AtomicBool::new(false),
        }))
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

/// The answer of a task to the call that waits for it. One is always
/// given: a task that ends without one has let the capture go.
#[derive(Clone, Default)]
struct Reply(Arc<Mutex<Waiting>>);

/// The answer, once there is one, and who waits for it.
type Waiting = (Option<SenseResult<()>>, Option<Waker>);

impl Reply {
    fn give(&self, answer: SenseResult<()>) {
        let mut slot = lock(&self.0);
        if slot.0.is_none() {
            slot.0 = Some(answer);
        }
        if let Some(w) = slot.1.take() {
            w.wake();
        }
    }

    async fn wait(self) -> SenseResult<()> {
        std::future::poll_fn(|cx| {
            let mut slot = lock(&self.0);
            match slot.0.take() {
                Some(answer) => Poll::Ready(answer),
                None => {
                    slot.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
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

/// The most of the person's own words a capture takes, and the longest.
const MAX_TERMS: usize = 200;
const MAX_TERM_CHARS: usize = 40;
/// The longest language tag, in bytes.
const MAX_LANGUAGE: usize = 35;

/// What was asked for, within its bounds.
fn checked(mut spec: CaptureSpec) -> Result<CaptureSpec, HostError> {
    let long = |t: &Term| {
        let mut all = t.sounds_like.iter().chain([&t.written]);
        all.any(|w| w.chars().count() > MAX_TERM_CHARS)
    };
    if spec.vocabulary.len() > MAX_TERMS || spec.vocabulary.iter().any(long) {
        let why =
            format!("At most {MAX_TERMS} words, each of at most {MAX_TERM_CHARS} characters.");
        return Err(HostError::InvalidInput(why));
    }
    if spec
        .language
        .as_ref()
        .is_some_and(|l| l.len() > MAX_LANGUAGE)
    {
        return Err(HostError::InvalidInput(
            "That is not a language tag.".into(),
        ));
    }
    spec.title = spec.title.map(crate::titles::titled).transpose()?;
    Ok(spec)
}

fn heard_from(source: &CaptureSource) -> Option<Source> {
    match source {
        CaptureSource::Mic => Some(Source::Mic),
        CaptureSource::System => Some(Source::System),
        _ => None,
    }
}

/// The app's own permission for each of `scopes` stands, without asking.
fn granted(inner: &Inner, slot: &Slot, kind: &ScopeKind, id: &str) -> bool {
    let Some(grants) = &inner.deps.grants else {
        return false;
    };
    let Some(effect) = access::grant_effect(Some(kind), &[]) else {
        return false;
    };
    let scope = access::Scope {
        kind: kind.clone(),
        id: id.into(),
        label: id.into(),
    };
    grants.check(&slot.app, &slot.id, &effect, &scope) == access::GrantAnswer::Allow
}

impl Inner {
    /// `fut`, or `None` after `ms`.
    async fn within<F: Future>(&self, ms: u64, fut: F) -> Option<F::Output> {
        let mut sleep = self.deps.spawner.sleep(ms);
        let mut fut = std::pin::pin!(fut);
        std::future::poll_fn(move |cx| match fut.as_mut().poll(cx) {
            Poll::Ready(v) => Poll::Ready(Some(v)),
            Poll::Pending => sleep.as_mut().poll(cx).map(|()| None),
        })
        .await
    }

    /// A dictation starts only where it could type, and never while a
    /// password field has the keyboard: what is said then may be the
    /// password.
    async fn can_type(&self, senses: &Senses) -> SenseResult<()> {
        let sink = senses.sink.as_ref();
        let sink = sink.ok_or_else(|| unavailable("Typing into other apps is not available."))?;
        let at = self.within(FOCUS_AT_START_MS, sink.focus()).await;
        match at.ok_or_else(|| unavailable("Typing did not answer."))?? {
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
        let senses = self.senses.as_ref();
        let senses = senses.ok_or_else(|| failed(unavailable("Recording is not available.")))?;
        let spec = checked(spec)?;
        let settings = &slot.cfg.preset.capture;
        let hold = senses.take();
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
        let busy = hold.is_none() || senses.listener.busy().is_some();
        judge(&request, grant, busy, person).map_err(|why| match why.code() {
            Some(code) => failed(SenseError::new(code, why.message())),
            None => HostError::MissingUserAction,
        })?;
        let Some(hold) = hold else {
            return Err(HostError::Busy);
        };
        let has = senses.listener.roles();
        let served = |r: &SpeechRole| has.iter().any(|(role, _)| role == r);
        let role = match spec.role {
            Some(role) => Some(role).filter(served),
            None => {
                let mut wanted = settings.roles.iter();
                wanted.find_map(|r| SpeechRole::named(r).filter(served))
            }
        };
        let role = role.ok_or_else(|| {
            let none = "No speech model is installed for this.";
            failed(SenseError::new(errors::SPEECH_NO_MODEL, none))
        })?;
        if spec.kind == CaptureKind::Dictation {
            self.can_type(senses).await.map_err(failed)?;
        }
        let max_ms = longest(&spec.kind).min(settings.max_ms.unwrap_or(u64::MAX));
        let mut listen = ListenSpec {
            session: slot.id.clone(),
            capture: CaptureId::from(""),
            sources: spec.sources.iter().filter_map(heard_from).collect(),
            role,
            language: spec.language.clone(),
            vocabulary: spec.vocabulary.clone(),
            partials: has.iter().any(|(r, partials)| *r == role && *partials),
            echo_cancel: spec.sources.len() > 1,
        };
        // The log says that a capture started before anything listens.
        let start = CaptureInput::Start {
            spec,
            role,
            max_ms,
            by: caller.decider(),
        };
        let outs = self.feed(slot, LoopInput::Capture(start));
        let id = outs.iter().find_map(|o| match o {
            Output::Capture(d) => Some(d.capture.clone()),
            _ => None,
        });
        let id = id.ok_or(HostError::SessionFailed)?;
        listen.capture = id.clone();
        let token = CancelToken::new();
        lock(&slot.captures).insert(id.clone(), token.clone());
        let reply = Reply::default();
        // A task of its own: a caller that goes away leaves nothing half
        // started.
        self.deps.spawner.spawn(Box::pin(listening(
            self.clone(),
            slot.clone(),
            (hold, token),
            listen,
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
        if cancel {
            // The task drops the stream, which cancels the capture.
            if let Some(token) = lock(&slot.captures).remove(&capture) {
                token.cancel();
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
            senses.listener.stop(&slot.id, &capture).await;
        }));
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
                Some(_) if !granted(&me, &slot, &ScopeKind::Typing, "cursor") => {
                    let why = "The app may no longer type into other apps.";
                    Err(SenseError::new(errors::CAPTURE_NOT_GRANTED, why))
                }
                Some(sink) => {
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

    fn may_go_on(&self, slot: &Slot, c: &CaptureInfo) -> bool {
        needs(&c.kind, &c.sources).all(|(kind, id)| granted(self, slot, &kind, id))
    }

    /// End every capture of the session: it is archived, or the engine
    /// stops.
    pub(crate) async fn interrupt_captures(self: &Arc<Self>, slot: &Arc<Slot>) {
        if !lock(&slot.lp).captures().is_empty() {
            self.apply(slot, LoopInput::Capture(CaptureInput::Interrupt))
                .await;
        }
    }

    /// One capture's stream, item by item, until it ends or the loop is
    /// done with it.
    async fn listen(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        senses: &Senses,
        spec: ListenSpec,
        reply: &Reply,
    ) -> EndReason {
        let id = spec.capture.clone();
        let mut stream = match senses.listener.start(spec).await {
            Ok(stream) => stream,
            Err(e) => return EndReason::Failed(e),
        };
        reply.give(Ok(()));
        let info = || {
            let open = lock(&slot.lp).captures();
            open.into_iter().find(|c| c.capture == id)
        };
        // Stopped before it had begun: the listener did not hear that.
        if info().is_some_and(|c| c.phase != CapturePhase::Listening) {
            senses.listener.stop(&slot.id, &id).await;
        }
        while let Some(heard) = next(&mut stream).await {
            let heard = match heard {
                Heard::Ended(why) => return why,
                heard => heard,
            };
            let capture = id.clone();
            let ends = matches!(heard, Heard::Final(_))
                && info().is_some_and(|c| !self.may_go_on(slot, &c));
            let input = match ends {
                true => CaptureInput::Revoked { capture },
                false => CaptureInput::Heard { capture, heard },
            };
            let outs = self.apply(slot, LoopInput::Capture(input)).await;
            // The loop is done with it, or the session failed.
            if outs.iter().any(|o| matches!(o, Output::Refused(_))) {
                return EndReason::Cancelled;
            }
        }
        EndReason::Failed(unavailable("Listening ended early."))
    }
}

/// The task of one capture: it has the listener until the stream is gone.
async fn listening(
    me: Arc<Inner>,
    slot: Arc<Slot>,
    (hold, token): (Hold, CancelToken),
    spec: ListenSpec,
    reply: Reply,
) {
    let capture = spec.capture.clone();
    me.flush(&slot).await;
    if slot.failed.load(SeqCst) {
        // Its start could not be saved: nothing may listen.
        token.cancel();
    }
    let work = CatchUnwind(Box::pin(me.listen(&slot, &hold.0, spec, &reply)));
    let why = match unless_cancelled(&token, work).await {
        // The loop has already ended it.
        None => {
            drop(hold);
            return reply.give(Err(SenseError::new(
                errors::CAPTURE_INTERRUPTED,
                "The recording was stopped before it began.",
            )));
        }
        Some(Ok(why)) => why,
        Some(Err(_)) => EndReason::Failed(unavailable("Listening failed.")),
    };
    // The next capture may start as soon as this one's end is in the log.
    drop(hold);
    lock(&slot.captures).remove(&capture);
    let answer = match &why {
        EndReason::Failed(e) => Err(e.clone()),
        _ => Ok(()),
    };
    let heard = Heard::Ended(why);
    let input = CaptureInput::Heard { capture, heard };
    me.apply(&slot, LoopInput::Capture(input)).await;
    reply.give(answer);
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

    /// Stop a capture: what was already said is still written down, and a
    /// dictation is typed where the person is now. `discard` throws it
    /// away: nothing more is written down or typed. For those who may start
    /// one; it needs no token, since stopping is always safe.
    pub fn stop_capture(
        &self,
        caller: &Caller,
        session: &SessionId,
        capture: &CaptureId,
        discard: bool,
    ) -> BoxFuture<'_, Result<(), HostError>> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let capture = capture.clone();
        Box::pin(async move {
            let slot = me.load(&caller, &session).await?;
            if harness_policy::may_answer(&caller.scope, &slot.app).is_err() {
                let why = "This app may not stop this recording.";
                return Err(failed(SenseError::new(errors::CAPTURE_CALLER, why)));
            }
            let stop = CaptureInput::Stop { capture, discard };
            let outs = me.apply(&slot, LoopInput::Capture(stop)).await;
            match outs.iter().any(|o| matches!(o, Output::Refused(_))) {
                true => Err(unknown()),
                false => Ok(()),
            }
        })
    }

    /// The captures that listen, or whose text is being typed: the caller's
    /// own app's, or every app's for the shell.
    pub fn list_captures(&self, caller: &Caller) -> Vec<CaptureInfo> {
        let slots: Vec<Arc<Slot>> = lock(&self.0.state).sessions.values().cloned().collect();
        slots
            .iter()
            .filter(|s| caller.scope.sees(&s.app))
            .flat_map(|s| lock(&s.lp).captures())
            .collect()
    }
}
