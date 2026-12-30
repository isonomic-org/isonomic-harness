// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted model: each request takes the next reply of its lane.
//!
//! A request's lane is the first added [`Lane`] that picks it, else
//! [`TITLE`] when its system text is the title prompt, [`SUMMARY`] when
//! its last message is the summary instruction alone (or, as before, its
//! system text is that instruction), else [`REPLY`]. Every request is
//! recorded with its lane and held to the request check
//! (`harness_log::check::check_request`) unless the test called
//! [`ScriptedModel::unchecked`]. In strict mode an empty lane is an
//! error and a request larger than the reported context fails; lenient (the
//! default), a request whose lane is empty takes the next reply of the
//! reply lane, as one queue did before lanes, and with that empty too it is
//! answered "OK.".

use super::faults::ModelFault;
use crate::exec::lock;
use crate::traits::{CancelToken, ModelCaps, ModelClient};
use harness_core::future::{iter, BoxStream, Stream};
use harness_core::{Clock, ErrorInfo, Millis, Usage};
use harness_log::check::check_request;
use harness_log::history::{is_summary_ask, SUMMARY_PROMPT, TITLE_PROMPT};
use harness_log::{ModelEvent, ModelRequest, ModelStop, RequestHints};
use std::collections::{BTreeMap, VecDeque};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

/// The code of a request no scripted reply is left for.
pub const SCRIPT_EXHAUSTED: &str = "model.script_exhausted";
/// The code of a request that failed the request check.
pub const BAD_REQUEST: &str = "test.bad_request";
/// The code of a request larger than the reported context.
pub const CONTEXT_OVERFLOW: &str = harness_core::runtime::errors::CONTEXT_OVERFLOW;
/// The built-in lane names.
pub const REPLY: &str = "reply";
/// See [`REPLY`].
pub const TITLE: &str = "title";
/// See [`REPLY`].
pub const SUMMARY: &str = "summary";

/// The violation the request check reports for a request with no system
/// text, which [`ScriptedModel::allow_empty_system`] lets through.
const EMPTY_SYSTEM: &str = "empty system text";

/// A scripted reply's events.
pub type Events = Vec<Result<ModelEvent, ErrorInfo>>;

/// A paced reply's events, each with the clock time it is yielded at.
pub type Timed = Vec<(Millis, Result<ModelEvent, ErrorInfo>)>;

/// One scripted reply.
pub enum Reply {
    /// Yield these events and end.
    Events(Events),
    /// Yield these events, then never yield again nor end.
    Hang(Events),
    /// Build the events from the request.
    From(Box<dyn FnOnce(&ModelRequest) -> Events + Send>),
    /// Yield what this stream yields, when it yields it.
    Stream(BoxStream<'static, Result<ModelEvent, ErrorInfo>>),
    /// Yield each event once the model's clock reads its time, then end,
    /// or, when `hangs`, never yield again nor end.
    Paced {
        /// The events, each with the clock time it is yielded at.
        events: Timed,
        /// Whether the reply then hangs.
        hangs: bool,
    },
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reply::Events(v) => f.debug_tuple("Events").field(v).finish(),
            Reply::Hang(v) => f.debug_tuple("Hang").field(v).finish(),
            Reply::From(_) => f.write_str("From(..)"),
            Reply::Stream(_) => f.write_str("Stream(..)"),
            Reply::Paced { events, hangs } => (f.debug_struct("Paced"))
                .field("events", events)
                .field("hangs", hangs)
                .finish(),
        }
    }
}

/// A request the model received.
#[derive(Clone, Debug)]
pub struct Seen {
    /// The lane the request belongs to.
    pub lane: String,
    /// The request.
    pub request: ModelRequest,
}

/// A lane a test adds: its name and which requests it takes.
#[derive(Clone, Copy, Debug)]
pub struct Lane {
    /// The name, unique in the model.
    pub name: &'static str,
    /// Whether a request belongs to this lane.
    pub pick: fn(&ModelRequest) -> bool,
}

/// A scripted model: each request takes the next reply of its lane.
#[derive(Default)]
pub struct ScriptedModel {
    /// Every request received, in order (kept for existing tests).
    pub requests: Mutex<Vec<ModelRequest>>,
    lanes: Mutex<Vec<Lane>>,
    queues: Mutex<BTreeMap<String, VecDeque<Reply>>>,
    seen: Mutex<Vec<Seen>>,
    strict: AtomicBool,
    unchecked: AtomicBool,
    empty_system: AtomicBool,
    /// The context size it reports; 0 stands for the default, 32,768.
    context: AtomicU64,
    /// Models that do not call tools, by name.
    no_tools: Mutex<Vec<String>>,
    /// The tokens per 1,000 letters it reports.
    rate: Mutex<Option<u32>>,
    /// What every `Done` reports in place of its own usage.
    usage: Mutex<Option<Usage>>,
    /// Whether it reports the prefix a request shares with the last one
    /// of its cache key.
    cached: AtomicBool,
    /// The clock a slow or paced reply waits on.
    pub(crate) clock: Mutex<Option<Arc<dyn Clock>>>,
    /// It reports that it takes pictures.
    vision: AtomicBool,
    /// The reading and writing rates it reports.
    speed: Mutex<Option<(u32, u32)>>,
}

impl std::fmt::Debug for ScriptedModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptedModel")
            .field("queues", &*lock(&self.queues))
            .field("seen", &lock(&self.seen).len())
            .field("strict", &self.strict.load(SeqCst))
            .finish_non_exhaustive()
    }
}

impl ScriptedModel {
    /// The same model, reporting that it takes pictures
    /// (`ModelCaps::vision`).
    pub fn with_vision(self) -> Self {
        self.vision.store(true, SeqCst);
        self
    }

    /// Queue a reply.
    pub fn push(&self, events: Vec<Result<ModelEvent, ErrorInfo>>) {
        self.push_on(REPLY, Reply::Events(events));
    }

    /// Queue a reply whose stream yields `events` and then never yields
    /// again nor ends, whatever its cancel token says.
    pub fn hang(&self, events: Vec<Result<ModelEvent, ErrorInfo>>) {
        self.push_on(REPLY, Reply::Hang(events));
    }

    /// The context size, in tokens, it reports for every model from now on.
    pub fn set_context(&self, tokens: u64) {
        self.context.store(tokens, SeqCst);
    }

    /// The tokens per 1,000 letters it reports for every model from now
    /// on (`ModelCaps::tokens_per_kchar`).
    pub fn set_rate(&self, per_kchar: Option<u32>) {
        *lock(&self.rate) = per_kchar;
    }

    /// The reading and writing rates, in thousandths of a token a second,
    /// it reports for every model from now on (`ModelCaps::read_mtps` and
    /// `write_mtps`).
    pub fn set_speed(&self, rates: Option<(u32, u32)>) {
        *lock(&self.speed) = rates;
    }

    /// Every later `Done` reports `usage`, whatever its reply says.
    pub fn usage(&self, usage: Usage) {
        *lock(&self.usage) = Some(usage);
    }

    /// From now on (or, with `false`, no longer) every `Done` reports as
    /// cached the estimate of what its request shares with the last request
    /// of the same cache key: system text, tools and leading messages. A
    /// [`Reply::Stream`] is passed on as it is.
    pub fn cached(&self, on: bool) {
        self.cached.store(on, SeqCst);
    }

    /// The hints of every request received, in order.
    pub fn seen_hints(&self) -> Vec<RequestHints> {
        let seen = lock(&self.seen);
        seen.iter().map(|s| s.request.hints.clone()).collect()
    }

    /// Report `model` as one that does not call tools from now on.
    pub fn without_tools(&self, model: &str) {
        lock(&self.no_tools).push(model.to_owned());
    }

    /// Queue a text reply.
    pub fn text(&self, text: &str) {
        self.text_on(REPLY, text);
    }

    /// Queue tool calls.
    pub fn calls(&self, calls: &[(&str, &str)]) {
        let mut v: Events = calls
            .iter()
            .map(|(t, i)| {
                Ok(ModelEvent::ToolCall {
                    tool: (*t).into(),
                    input: (*i).into(),
                })
            })
            .collect();
        v.push(Ok(done(ModelStop::ToolUse)));
        self.push(v);
    }

    /// From now on an empty lane is an error and [`ScriptedModel::finish`]
    /// counts what is left; requests are also held to the reported context
    /// size.
    pub fn strict(&self) {
        self.strict.store(true, SeqCst);
    }

    /// Turn the request check off for a test that sends a bad request on
    /// purpose. It is on by default.
    pub fn unchecked(&self) {
        self.unchecked.store(true, SeqCst);
    }

    /// Let requests with an empty system text through the request check,
    /// every other rule still applying: for sessions on presets that set
    /// no persona text, as some committed fixtures were scripted.
    pub fn allow_empty_system(&self) {
        self.empty_system.store(true, SeqCst);
    }

    /// Add a lane. Added lanes are tried before the built-in ones, in the
    /// order added.
    pub fn lane(&self, lane: Lane) {
        let mut lanes = lock(&self.lanes);
        let builtin = [REPLY, TITLE, SUMMARY].contains(&lane.name);
        if builtin || lanes.iter().any(|l| l.name == lane.name) {
            panic!("lane {} is already there", lane.name);
        }
        lanes.push(lane);
    }

    /// Queue a reply on a lane (a built-in name or an added one).
    pub fn push_on(&self, lane: &str, reply: Reply) {
        let known = [REPLY, TITLE, SUMMARY].contains(&lane)
            || lock(&self.lanes).iter().any(|l| l.name == lane);
        if !known {
            panic!("no lane {lane}");
        }
        let mut queues = lock(&self.queues);
        queues.entry(lane.to_owned()).or_default().push_back(reply);
    }

    /// Queue a text reply on a lane.
    pub fn text_on(&self, lane: &str, text: &str) {
        let events = vec![Ok(ModelEvent::Text(text.into())), Ok(done(ModelStop::End))];
        self.push_on(lane, Reply::Events(events));
    }

    /// Queue a reply that fails with this code and message.
    pub fn fail(&self, code: &str, message: &str) {
        self.push(vec![Err(ErrorInfo::new(code, message))]);
    }

    /// Queue a model fault on the reply lane. A `Slow` fault waits on the
    /// clock of [`ScriptedModel::use_clock`], which a `MemoryHost` sets.
    pub fn fault(&self, fault: ModelFault) {
        self.push_on(REPLY, fault.reply(&self.clock()));
    }

    /// How many replies are queued on a lane.
    pub fn left(&self, lane: &str) -> usize {
        lock(&self.queues).get(lane).map_or(0, VecDeque::len)
    }

    /// Every request received, with its lane.
    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.seen).clone()
    }

    /// The lane of every request received, in order.
    pub fn lanes(&self) -> Vec<String> {
        lock(&self.seen).iter().map(|s| s.lane.clone()).collect()
    }

    /// `Ok` when no reply is left on any lane; else the lanes with what is
    /// left, sorted by name and joined by ", ": `"summary: 1 unused"`.
    pub fn finish(&self) -> Result<(), String> {
        let left: Vec<String> = lock(&self.queues)
            .iter()
            .filter(|(_, q)| !q.is_empty())
            .map(|(lane, q)| format!("{lane}: {} unused", q.len()))
            .collect();
        match left.is_empty() {
            true => Ok(()),
            false => Err(left.join(", ")),
        }
    }

    /// The clock a slow reply waits on; a `MemoryHost` gives its own.
    pub fn use_clock(&self, clock: Arc<dyn Clock>) {
        *lock(&self.clock) = Some(clock);
    }

    /// The clock of [`ScriptedModel::use_clock`], else one stopped at 0.
    fn clock(&self) -> Arc<dyn Clock> {
        let clock = lock(&self.clock).clone();
        clock.unwrap_or_else(|| Arc::new(harness_core::clock::FixedClock(0)))
    }

    /// The lane a request belongs to.
    fn lane_of(&self, request: &ModelRequest) -> String {
        if let Some(l) = lock(&self.lanes).iter().find(|l| (l.pick)(request)) {
            return l.name.to_owned();
        }
        let lane = match request.system.as_str() {
            TITLE_PROMPT => TITLE,
            SUMMARY_PROMPT => SUMMARY,
            _ if is_summary_ask(&request.messages) => SUMMARY,
            _ => REPLY,
        };
        lane.to_owned()
    }

    /// The tokens of `request` a server that keeps the last request of
    /// each cache key would find in its cache; 0 when that is off.
    fn cached_tokens(&self, request: &ModelRequest) -> u64 {
        if !self.cached.load(SeqCst) || request.hints.cache_key.is_none() {
            return 0;
        }
        let seen = lock(&self.seen);
        let key = &request.hints.cache_key;
        let last = seen
            .iter()
            .rev()
            .find(|s| s.request.hints.cache_key == *key);
        let Some(last) = last.map(|s| &s.request) else {
            return 0;
        };
        let head = |r: &ModelRequest| (r.model.clone(), r.system.clone(), r.tools.clone());
        if head(last) != head(request) {
            return 0;
        }
        let pairs = last.messages.iter().zip(&request.messages);
        let shared = pairs.take_while(|(a, b)| a == b).count();
        let mut prefix = request.clone();
        prefix.messages.truncate(shared);
        prefix.estimate_tokens()
    }

    /// `events` with the usage the knobs ask for.
    fn metered(&self, mut events: Events, cached: u64) -> Events {
        let fixed = *lock(&self.usage);
        for e in &mut events {
            if let Ok(ModelEvent::Done { usage, .. }) = e {
                *usage = fixed.unwrap_or(*usage);
                if cached > 0 {
                    usage.cached_tokens = cached;
                    usage.input_tokens = usage.input_tokens.max(cached);
                }
            }
        }
        events
    }

    /// What the request check says of a request, joined; `None` when it
    /// passes or the check is off.
    fn violations(&self, request: &ModelRequest) -> Option<String> {
        if self.unchecked.load(SeqCst) {
            return None;
        }
        let mut found = check_request(request, false);
        if self.empty_system.load(SeqCst) {
            found.retain(|v| v != EMPTY_SYSTEM);
        }
        (!found.is_empty()).then(|| found.join("; "))
    }

    /// The next reply for a request of `lane`.
    fn take(&self, lane: &str, strict: bool) -> Option<Reply> {
        let mut queues = lock(&self.queues);
        let own = queues.get_mut(lane).and_then(VecDeque::pop_front);
        match (own, strict) {
            (Some(r), _) => Some(r),
            (None, false) => queues.get_mut(REPLY).and_then(VecDeque::pop_front),
            (None, true) => None,
        }
    }
}

/// The event that ends a reply, with usage 100 in and 10 out.
pub fn done(stop: ModelStop) -> ModelEvent {
    ModelEvent::Done {
        stop,
        usage: Usage {
            input_tokens: 100,
            output_tokens: 10,
            ..Usage::default()
        },
    }
}

impl ModelClient for ScriptedModel {
    fn caps(&self, model: &str) -> ModelCaps {
        let speed = *lock(&self.speed);
        ModelCaps {
            prefill: true,
            reasoning: true,
            tools: !lock(&self.no_tools).iter().any(|m| m == model),
            context_tokens: match self.context.load(SeqCst) {
                0 => 32_768,
                n => n,
            },
            tokens_per_kchar: *lock(&self.rate),
            vision: self.vision.load(SeqCst),
            read_mtps: speed.map(|(r, _)| r),
            write_mtps: speed.map(|(_, w)| w),
        }
    }

    fn stream(
        &self,
        req: ModelRequest,
        _cancel: CancelToken,
    ) -> BoxStream<'static, Result<ModelEvent, ErrorInfo>> {
        let lane = self.lane_of(&req);
        let cached = self.cached_tokens(&req);
        lock(&self.requests).push(req.clone());
        lock(&self.seen).push(Seen {
            lane: lane.clone(),
            request: req.clone(),
        });
        if let Some(found) = self.violations(&req) {
            return iter(vec![Err(ErrorInfo::new(BAD_REQUEST, found))]);
        }
        let strict = self.strict.load(SeqCst);
        if strict && req.estimate_tokens() > self.caps(&req.model).context_tokens {
            let message = "The request is larger than the model's context.";
            return iter(vec![Err(ErrorInfo::new(CONTEXT_OVERFLOW, message))]);
        }
        match self.take(&lane, strict) {
            Some(Reply::Events(v)) => iter(self.metered(v, cached)),
            Some(Reply::Hang(v)) => Box::pin(Hangs(self.metered(v, cached).into())),
            Some(Reply::From(f)) => iter(self.metered(f(&req), cached)),
            Some(Reply::Stream(s)) => s,
            Some(Reply::Paced { events, hangs }) => {
                let (times, events): (Vec<_>, Vec<_>) = events.into_iter().unzip();
                let events = times.into_iter().zip(self.metered(events, cached));
                Box::pin(Paced {
                    clock: self.clock(),
                    events: events.collect(),
                    hangs,
                })
            }
            None if strict => {
                let message = format!("No scripted reply is left on lane {lane}.");
                iter(vec![Err(ErrorInfo::new(SCRIPT_EXHAUSTED, message))])
            }
            None => {
                let ok = vec![Ok(ModelEvent::Text("OK.".into())), Ok(done(ModelStop::End))];
                iter(self.metered(ok, cached))
            }
        }
    }
}

/// A stream that yields its items, then stays pending for good. It never
/// wakes its waker, on purpose: nothing will ever be ready.
struct Hangs<T>(VecDeque<T>);

impl<T> Stream for Hangs<T> {
    type Item = T;

    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<T>> {
        match self.get_mut().0.pop_front() {
            Some(item) => Poll::Ready(Some(item)),
            None => Poll::Pending,
        }
    }
}

impl<T> Unpin for Hangs<T> {}

/// The stream of a [`Reply::Paced`]. Like the slow fault's, it does not
/// keep or wake the waker: its driver polls it again on its own.
struct Paced {
    clock: Arc<dyn Clock>,
    events: VecDeque<(Millis, Result<ModelEvent, ErrorInfo>)>,
    hangs: bool,
}

impl Stream for Paced {
    type Item = Result<ModelEvent, ErrorInfo>;

    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let me = self.get_mut();
        match me.events.front() {
            Some((at, _)) if *at > me.clock.now_ms() => Poll::Pending,
            Some(_) => Poll::Ready(me.events.pop_front().map(|(_, e)| e)),
            None if me.hangs => Poll::Pending,
            None => Poll::Ready(None),
        }
    }
}
