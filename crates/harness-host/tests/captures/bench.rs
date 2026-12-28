// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A host with a senses kit whose listener, sink and store are scripted,
//! and can be slow or break. The capture tests and the dictation tests
//! share it.
#![allow(dead_code)]

use harness_core::access;
use harness_core::capture::*;
use harness_core::future::{BoxFuture, BoxStream, Stream};
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, SessionMeta, SessionStore, StoreError};
use harness_senses::dictation::sink::{Focus, Inserted, ScriptedSink, SinkResult, TextSink};
use harness_senses::transcript::{HeardSegment, Source};
use harness_senses::{
    Heard, ListenSpec, Listener, ScriptedListener, SenseResult, SensesKit, SpeechRole,
};
use harness_toolkit::Standing;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Open unless shut; who comes while it is shut waits.
#[derive(Default)]
pub struct Gate(Mutex<(bool, Vec<Waker>)>);

impl Gate {
    pub fn shut(&self) {
        self.0.lock().unwrap().0 = true;
    }

    pub fn open(&self) {
        let waiting = {
            let mut gate = self.0.lock().unwrap();
            gate.0 = false;
            std::mem::take(&mut gate.1)
        };
        waiting.into_iter().for_each(Waker::wake);
    }

    async fn pass(&self) {
        std::future::poll_fn(|cx| {
            let mut gate = self.0.lock().unwrap();
            if !gate.0 {
                return Poll::Ready(());
            }
            gate.1.push(cx.waker().clone());
            Poll::Pending
        })
        .await
    }
}

/// What can go wrong around the host.
#[derive(Default)]
pub struct Faults {
    /// The listener begins to listen.
    pub start: Gate,
    pub start_panics: AtomicBool,
    pub stream_panics: AtomicBool,
    /// The listener does not hear a stop.
    pub deaf: AtomicBool,
    pub stop_panics: AtomicBool,
    pub cancel_panics: AtomicBool,
    /// The sink says what has the keyboard.
    pub focus: Gate,
    pub focus_panics: AtomicBool,
    /// The sink types.
    pub insert: Gate,
    pub insert_panics: AtomicBool,
    /// The store appends.
    pub append: Gate,
    pub append_fails: AtomicBool,
}

struct Ear(Arc<ScriptedListener>, Arc<Faults>);

struct Breaks;

impl Stream for Breaks {
    type Item = Heard;
    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Heard>> {
        panic!("the stream broke")
    }
}

impl Listener for Ear {
    fn start(&self, spec: ListenSpec) -> BoxFuture<'_, SenseResult<BoxStream<'static, Heard>>> {
        Box::pin(async move {
            self.1.start.pass().await;
            assert!(!self.1.start_panics.load(SeqCst), "the start broke");
            if self.1.stream_panics.load(SeqCst) {
                let broken: BoxStream<'static, Heard> = Box::pin(Breaks);
                return Ok(broken);
            }
            self.0.start(spec).await
        })
    }
    fn stop<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        assert!(!self.1.stop_panics.load(SeqCst), "the stop broke");
        match self.1.deaf.load(SeqCst) {
            true => Box::pin(async {}),
            false => self.0.stop(session, capture),
        }
    }
    fn cancel<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        assert!(!self.1.cancel_panics.load(SeqCst), "the cancel broke");
        self.0.cancel(session, capture)
    }
    fn roles(&self) -> Vec<harness_senses::listener::RoleInfo> {
        self.0.roles()
    }
    fn busy(&self) -> Option<(SessionId, CaptureId)> {
        self.0.busy()
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.0.forget(sessions)
    }
    fn status(&self) -> harness_senses::listener::ListenerStatus {
        self.0.status()
    }
    fn pause<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, SenseResult<()>> {
        self.0.pause(s, c)
    }
    fn resume<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, SenseResult<()>> {
        self.0.resume(s, c)
    }
}

struct Hand(Arc<ScriptedSink>, Arc<Faults>);

impl TextSink for Hand {
    fn focus(&self) -> BoxFuture<'_, SinkResult<Focus>> {
        assert!(!self.1.focus_panics.load(SeqCst), "the focus broke");
        Box::pin(async move {
            self.1.focus.pass().await;
            self.0.focus().await
        })
    }
    fn insert<'a>(
        &'a self,
        session: &'a SessionId,
        text: &'a str,
        at: &'a Focus,
    ) -> BoxFuture<'a, SinkResult<Inserted>> {
        assert!(!self.1.insert_panics.load(SeqCst), "the typing broke");
        Box::pin(async move {
            self.1.insert.pass().await;
            self.0.insert(session, text, at).await
        })
    }
    fn copy<'a>(&'a self, session: &'a SessionId, text: &'a str) -> BoxFuture<'a, SinkResult<()>> {
        self.0.copy(session, text)
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.0.forget(sessions)
    }
}

struct Disk(Arc<MemoryStore>, Arc<Faults>);

impl SessionStore for Disk {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            // Never at once, as no real disk is.
            let mut waited = false;
            std::future::poll_fn(|cx| {
                if std::mem::replace(&mut waited, true) {
                    return Poll::Ready(());
                }
                cx.waker().wake_by_ref();
                Poll::Pending
            })
            .await;
            self.1.append.pass().await;
            if self.1.append_fails.load(SeqCst) {
                return Err(StoreError::Backend("the disk is full".into()));
            }
            self.0.append(session, events).await
        })
    }
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        self.0.read(session, after, limit)
    }
    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        self.0.put_meta(meta)
    }
    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.0.get_meta(session)
    }
    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.0.list_meta(owner, after, limit)
    }
    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        self.0.purge(sessions)
    }
    fn replace<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        self.0.replace(session, events)
    }
}

/// The answer to a start that runs beside the test.
pub type Started = Arc<Mutex<Option<Result<CaptureId, HostError>>>>;

pub struct Bench {
    pub m: MemoryHost,
    pub ear: Arc<ScriptedListener>,
    pub hand: Arc<ScriptedSink>,
    pub app: Caller,
    pub s: SessionId,
    pub faults: Arc<Faults>,
    pub mark: Arc<harness_senses::capture::MemoryIndicator>,
    /// What says text aloud; each utterance plays until stopped.
    pub voice: Arc<harness_senses::speech::ScriptedSpeaker>,
}

pub fn scope(kind: ScopeKind, id: &str) -> access::Scope {
    access::Scope {
        kind,
        id: id.into(),
        label: id.into(),
    }
}

pub fn mic() -> access::Scope {
    scope(ScopeKind::Audio, "mic")
}

pub fn system() -> access::Scope {
    scope(ScopeKind::Audio, "system")
}

pub fn cursor() -> access::Scope {
    scope(ScopeKind::Typing, "cursor")
}

pub fn final_(start_ms: u64, end_ms: u64, text: &str) -> Heard {
    Heard::Final(HeardSegment {
        source: Source::Mic,
        start_ms,
        end_ms,
        text: text.into(),
        language: None,
        speech_ms: 0,
        local: None,
        forced: false,
        audio_ms: 0,
        work_ms: 0,
    })
}

pub fn dictation() -> CaptureSpec {
    CaptureSpec {
        kind: CaptureKind::Dictation,
        sources: vec![CaptureSource::Mic],
        role: None,
        language: Some("en".into()),
        vocabulary: Vec::new(),
        title: None,
        dictation: None,
    }
}

/// A meeting that hears the microphone and the computer.
pub fn meeting() -> CaptureSpec {
    CaptureSpec {
        kind: CaptureKind::Meeting,
        sources: vec![CaptureSource::Mic, CaptureSource::System],
        title: Some("Weekly".into()),
        ..dictation()
    }
}

pub fn bench_with(ear: ScriptedListener, sink: bool, preset: &str) -> Bench {
    let meeting = own_preset("meeting", "[\"dictation\", \"voice_input\", \"meeting\"]");
    let own = (preset == "meeting").then_some(meeting.as_str());
    bench_on(ear, sink, preset, own)
}

/// An app's own preset `id` whose captures are of `kinds`, a TOML list.
pub fn own_preset(id: &str, kinds: &str) -> String {
    format!(
        "id = \"{id}\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"Help.\"\n\
         [model]\nid = \"test:scripted\"\n[tools]\nallow = []\n[limits]\ntokens = 400000\n\
         steps = 48\nwall_ms = 600000\n[capture]\nkinds = {kinds}\n[post_turn]\ntitle = \"off\"\n"
    )
}

/// The built-in dictation preset as the app's own `dictation-own`, with
/// these lines added to its `[capture]` table.
pub fn dictation_with(capture: &str) -> Bench {
    let text = include_str!("../../../harness-preset/presets/dictation.toml")
        .replace("id = \"dictation\"", "id = \"dictation-own\"")
        .replace("[capture]\n", &format!("[capture]\n{capture}\n"))
        .replace(
            "[post_turn]",
            "[limits]\ntokens = 400000\nsteps = 48\nwall_ms = 600000\n\n[post_turn]",
        );
    bench_on(listener(), true, "dictation-own", Some(&text))
}

/// A bench whose session runs on `preset`: a built-in one, or the app's
/// own, written out in `own`.
pub fn bench_on(ear: ScriptedListener, sink: bool, preset: &str, own: Option<&str>) -> Bench {
    let ear = Arc::new(ear);
    let hand = Arc::new(ScriptedSink::new());
    let faults = Arc::new(Faults::default());
    let typing = Hand(hand.clone(), faults.clone());
    let typing = sink.then(|| Arc::new(typing) as Arc<dyn TextSink>);
    let hears = Arc::new(Ear(ear.clone(), faults.clone()));
    let disk = faults.clone();
    let mark = Arc::new(harness_senses::capture::MemoryIndicator::new());
    let shows = mark.clone() as Arc<dyn harness_senses::capture::Indicator>;
    let voice =
        harness_senses::speech::ScriptedSpeaker::new(vec![harness_senses::speech::voice("v1")]);
    let voice = Arc::new(voice.held());
    let m = MemoryHost::builder()
        .kit(SensesKit::new(hears, typing, Some(shows)))
        .speaker(voice.clone())
        .store_over(|store| Arc::new(Disk(store, disk)))
        .build();
    let app = m.caller(&m.app_token("voice", AppKind::FirstParty));
    if let Some(text) = own {
        m.block_on(m.host.put_preset(&app, text.into())).unwrap();
    }
    let made = m
        .host
        .create_session(&app, &preset.into(), Default::default());
    let s = m.block_on(made).unwrap();
    let b = Bench {
        m,
        ear,
        hand,
        app,
        s,
        faults,
        mark,
        voice,
    };
    b.grant(mic(), Effect::ReadsPrivateData);
    b.grant(cursor(), Effect::ModifiesData);
    b
}

/// A listener with both roles ready, that hears a last line after a stop.
pub fn listener() -> ScriptedListener {
    let tail = vec![final_(2_000, 2_900, "see you there")];
    ScriptedListener::default()
        .with_roles(vec![
            harness_senses::listener::RoleInfo::ready(SpeechRole::Fast, false),
            harness_senses::listener::RoleInfo::ready(SpeechRole::Accurate, true),
        ])
        .with_tail(tail)
}

pub fn bench() -> Bench {
    bench_with(listener(), true, "dictation")
}

pub fn code<T: std::fmt::Debug>(r: Result<T, HostError>) -> String {
    match r {
        Err(HostError::Capture { code, .. }) => code,
        other => format!("{other:?}"),
    }
}

impl Bench {
    pub fn grant(&self, scope: access::Scope, effect: Effect) {
        self.m.grants.issue(Standing {
            app: "voice".into(),
            effect,
            scope,
            ask_first: false,
        });
    }

    pub fn token(&self) -> Option<UserActionToken> {
        let kind = CaptureKind::Dictation;
        let mic = [CaptureSource::Mic];
        Some(self.m.capture_action(&self.app, &self.s, kind, &mic))
    }

    /// A token for a capture of `spec`'s kind and sources.
    pub fn token_for(&self, spec: &CaptureSpec) -> Option<UserActionToken> {
        let (kind, sources) = (spec.kind.clone(), &spec.sources);
        Some(self.m.capture_action(&self.app, &self.s, kind, sources))
    }

    /// Start a meeting of the microphone and the computer, with its token.
    pub fn start_meeting(&self) -> Result<CaptureId, HostError> {
        self.grant(system(), Effect::ReadsPrivateData);
        let token = self.token_for(&meeting());
        let host = &self.m.host;
        self.m
            .block_on(host.start_capture(&self.app, &self.s, meeting(), token))
    }

    pub fn start_with(&self, token: Option<UserActionToken>) -> Result<CaptureId, HostError> {
        let host = &self.m.host;
        self.m
            .block_on(host.start_capture(&self.app, &self.s, dictation(), token))
    }

    pub fn start(&self) -> Result<CaptureId, HostError> {
        self.start_with(self.token())
    }

    /// A start whose answer may come later.
    pub fn starting(&self) -> Started {
        let answer = Started::default();
        let (host, app, s, token) = (
            self.m.host.clone(),
            self.app.clone(),
            self.s.clone(),
            self.token(),
        );
        let to = answer.clone();
        self.m.spawner.spawn(Box::pin(async move {
            let got = host.start_capture(&app, &s, dictation(), token).await;
            *to.lock().unwrap() = Some(got);
        }));
        self.m.run();
        answer
    }

    pub fn stop(&self, id: &CaptureId, discard: bool) -> Result<(), HostError> {
        let host = &self.m.host;
        self.m
            .block_on(host.stop_capture(&self.app, &self.s, id, stopped(discard)))
    }

    pub fn hear(&self, heard: Heard) {
        self.ear.hear(heard);
        self.m.run();
    }

    /// The session's capture events, after `capture.start`.
    pub fn ends(&self) -> Vec<CaptureEnd> {
        let log = self.m.log(&self.s);
        let end = |e: &SessionEvent| match &e.event {
            Event::CaptureEnd(c) => Some(c.clone()),
            _ => None,
        };
        log.iter().filter_map(end).collect()
    }

    pub fn delivered(&self) -> Vec<CaptureDelivered> {
        let log = self.m.log(&self.s);
        let done = |e: &SessionEvent| match &e.event {
            Event::CaptureDelivered(c) => Some(c.clone()),
            _ => None,
        };
        log.iter().filter_map(done).collect()
    }

    pub fn open(&self) -> usize {
        self.m.host.list_captures(&self.app).len()
    }

    pub fn types(&self) -> Vec<&'static str> {
        let log = self.m.log(&self.s);
        let own = log.iter().map(|e| e.event.type_name());
        own.filter(|t| t.starts_with("capture.") || *t == "transcript")
            .map(|t| t.to_owned().leak() as &'static str)
            .collect()
    }

    /// Nothing listens, nothing is open, and the next one can start.
    pub fn free(&self) {
        assert_eq!(self.ear.busy(), None);
        assert_eq!(self.open(), 0);
        self.start().expect("the next capture starts");
    }
}

/// A focus in `app`'s text field `id`; secure when asked.
pub fn focus_in(app: &str, id: &str, secure: bool) -> Focus {
    Focus {
        app: AppRef {
            id: app.into(),
            name: app.into(),
        },
        field: Some("text field".into()),
        secure,
        protected: false,
        id: id.into(),
        before: None,
        after: None,
        selection: false,
    }
}

impl Bench {
    /// What the field in front holds, without the cursor.
    pub fn typed(&self) -> String {
        self.hand.field_text().replace('|', "")
    }

    /// A password field has the keyboard, or not.
    pub fn secure(&self, on: bool) {
        self.hand
            .set_focus(focus_in("com.example.editor", "f1", on));
    }
}

/// A stop that keeps the capture, or throws it away.
pub fn stopped(discard: bool) -> StopInput {
    StopInput {
        notes: None,
        discard,
    }
}

/// A stop that throws the capture away.
pub fn discarded() -> StopInput {
    stopped(true)
}
