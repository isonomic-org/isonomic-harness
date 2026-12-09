// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host core: session slots, feeding the loop, and dispatch of model
//! requests and tools. Persist-then-publish and faults are in `flush`.

use crate::events::Hub;
use crate::exec::{lock, CatchUnwind};
use crate::flush::panic_text;
use crate::traits::*;
use crate::types::*;
use harness_core::future::{next, BoxFuture};
use harness_core::*;
use harness_log::{ModelEvent, SessionMeta};
use harness_loop::{Input as LoopInput, Output, Session};
use harness_policy::{Approvals, Limits, Meter};
use harness_preset::Ceiling;
use harness_tools::{Handler, Registry, Tool};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

/// Everything the engine supplies.
#[derive(Clone)]
pub struct Deps {
    /// The event log and registry rows.
    pub store: Arc<dyn SessionStore>,
    /// Models.
    pub model: Arc<dyn ModelClient>,
    /// Client tool delivery.
    pub clients: Arc<dyn ClientToolChannel>,
    /// Tokens to callers.
    pub scopes: Arc<dyn ScopeResolver>,
    /// Attachments and artifacts.
    pub blobs: Arc<dyn BlobStore>,
    /// Background work.
    pub spawner: Arc<dyn Spawner>,
    /// Time.
    pub clock: Arc<dyn Clock>,
    /// Session work, with faults reported.
    pub executor: Arc<dyn Executor>,
    /// The person's locale.
    pub locale: Arc<dyn Locale>,
    /// Grants, for the tool kits (`docs/kits.md`); `None` offers no kit
    /// tool.
    pub grants: Option<Arc<dyn harness_toolkit::Grants>>,
    /// The person's linked folders, for the files kit; `None` registers no
    /// files tool.
    pub files: Option<Arc<dyn harness_toolkit::files::FileSystem>>,
    /// The skill store (`docs/skills.md`); `None` offers no skills.
    pub skills: Option<Arc<dyn harness_skills::SkillStore>>,
    /// The web and browser kits' services (`docs/kits-web.md`); each is
    /// optional.
    pub web: crate::WebDeps,
    /// Where commands run, for the shell kit (`docs/kits.md`); `None`
    /// registers no shell tool. The kit also needs `grants`.
    pub exec: Option<Arc<dyn harness_toolkit::shell::ExecBackend>>,
}

/// Host settings.
#[derive(Clone)]
pub struct HostConfig {
    /// The most an app's preset may allow.
    pub ceiling: Ceiling,
    /// Limits per session, across its turns.
    pub session_limits: Limits,
    /// Limits per app, across its sessions.
    pub app_limits: Limits,
    /// Engine tools; a preset offers those it names.
    pub tools: Vec<Arc<dyn Tool>>,
    /// Each subscriber's live queue.
    pub subscriber_queue: usize,
    /// How often the watchdog looks, in milliseconds.
    pub watchdog_ms: u64,
    /// The hardware profile sessions run under.
    pub profile: Option<Profile>,
}

pub(crate) struct State {
    pub(crate) sessions: BTreeMap<SessionId, Arc<Slot>>,
    pub(crate) presets: BTreeMap<(Option<AppId>, PresetId), Vec<StoredPreset>>,
    pub(crate) approvals: Approvals,
    // Approval, question and call ids are minted per session, so each
    // index is keyed by (session, id).
    pub(crate) decided: BTreeSet<(SessionId, ApprovalId)>,
    pub(crate) questions: BTreeSet<(SessionId, QuestionId)>,
    pub(crate) client_calls: BTreeSet<(SessionId, CallId)>,
    /// Client results that came before their call was dispatched.
    pub(crate) early: BTreeMap<(SessionId, CallId), ClientOutcome>,
    pub(crate) audit: Vec<AuditRecord>,
    pub(crate) handles: Vec<RunHandle>,
    pub(crate) app_meters: BTreeMap<AppId, Meter>,
    /// Apps being purged: they get no new session and load none.
    pub(crate) purging: BTreeSet<AppId>,
    /// How many purges have ended, and the count at which each app's
    /// latest one did: a session read from the store before that is gone.
    pub(crate) purges: u64,
    pub(crate) last_purge: BTreeMap<AppId, u64>,
    /// Purged sessions whose log took an append the store then could not
    /// delete: they have no row, so the app's next purge is told here.
    pub(crate) unpurged: BTreeMap<SessionId, AppId>,
    /// Purges that wait for another purge of their app to end.
    pub(crate) purge_waiters: Vec<std::task::Waker>,
}

pub(crate) struct Slot {
    pub(crate) id: SessionId,
    pub(crate) app: AppId,
    pub(crate) meta: Mutex<SessionMeta>,
    pub(crate) lp: Mutex<Session>,
    pub(crate) cfg: harness_loop::Config,
    pub(crate) location_opt_in: bool,
    pub(crate) outbox: Mutex<VecDeque<Output>>,
    pub(crate) flushing: AtomicBool,
    pub(crate) hub: Hub,
    pub(crate) gen: AtomicU64,
    pub(crate) tokens: Mutex<BTreeMap<StepId, CancelToken>>,
    pub(crate) last_progress: AtomicU64,
    pub(crate) failed: AtomicBool,
    /// The host has rebuilt this session's loop from the log after its
    /// own work failed; it does so once.
    pub(crate) resealed: AtomicBool,
    /// The session was purged: nothing more is saved or published.
    pub(crate) purged: AtomicBool,
    pub(crate) inject_panic: AtomicBool,
    pub(crate) inject_hang: AtomicBool,
    pub(crate) registry: Mutex<Registry>,
    pub(crate) meter: Mutex<Meter>,
    /// The scope each resolved kit call touches, until it runs.
    pub(crate) scopes: Mutex<BTreeMap<CallId, harness_core::access::Scope>>,
    /// The largest kit result, from the capability table.
    pub(crate) result_cap: Option<usize>,
    /// The engine tool work running for the session; a purge ends it.
    pub(crate) tools: crate::running::Running,
}

pub(crate) struct Inner {
    pub(crate) deps: Deps,
    pub(crate) cfg: HostConfig,
    pub(crate) state: Mutex<State>,
    pub(crate) ids: AtomicU64,
    /// Every session id in the store at first mint, and each one minted
    /// since; never reused, even after a purge.
    pub(crate) minted: Mutex<Option<BTreeSet<SessionId>>>,
    /// The skill tools and what each session may load.
    pub(crate) skills: Option<Arc<harness_skills::SkillKit>>,
    /// The web and browser kits.
    pub(crate) web: crate::web::WebKits,
    /// The shell tools, to pass a cancelled call's stop on to.
    pub(crate) shell: Vec<Arc<harness_toolkit::shell::ShellTool>>,
}

/// The host. Cheap to clone; every clone is the same host.
#[derive(Clone)]
pub struct Host(pub(crate) Arc<Inner>);

impl Host {
    /// Build the host over the engine's traits, with the built-in presets,
    /// and start the watchdog.
    pub fn new(deps: Deps, mut cfg: HostConfig) -> Self {
        if let Some(fs) = &deps.files {
            cfg.tools
                .extend(harness_toolkit::files::files_kit(fs.clone()));
        }
        let web = crate::web::WebKits::new(&deps.web);
        cfg.tools.extend(web.tools());
        let shell = match (&deps.exec, &deps.grants) {
            (Some(x), Some(g)) => harness_toolkit::shell::shell_kit(x.clone(), g.clone()),
            _ => Vec::new(),
        };
        cfg.tools.extend(shell.iter().map(|t| t.tool()));
        let skills = deps.skills.clone().map(harness_skills::SkillKit::new);
        cfg.tools.extend(skills.iter().flat_map(|k| k.tools()));
        let mut presets = BTreeMap::new();
        for (text, parsed) in harness_preset::builtins() {
            if let Some(p) = parsed.preset.clone() {
                presets.insert(
                    (None, p.reference.id.clone()),
                    vec![StoredPreset {
                        reference: p.reference.clone(),
                        owner: None,
                        text: text.to_owned(),
                        preset: Some(p),
                        diagnostics: parsed.diagnostics,
                    }],
                );
            }
        }
        let inner = Arc::new(Inner {
            deps,
            cfg,
            state: Mutex::new(State {
                sessions: BTreeMap::new(),
                presets,
                approvals: Approvals::new(),
                decided: BTreeSet::new(),
                questions: BTreeSet::new(),
                client_calls: BTreeSet::new(),
                early: BTreeMap::new(),
                audit: Vec::new(),
                handles: Vec::new(),
                app_meters: BTreeMap::new(),
                purging: BTreeSet::new(),
                purges: 0,
                last_purge: BTreeMap::new(),
                unpurged: BTreeMap::new(),
                purge_waiters: Vec::new(),
            }),
            ids: AtomicU64::new(0),
            minted: Mutex::new(None),
            skills,
            web,
            shell,
        });
        let watch = Arc::downgrade(&inner);
        let sleep_ms = inner.cfg.watchdog_ms.max(1);
        let spawner = inner.deps.spawner.clone();
        inner.deps.spawner.spawn(Box::pin(async move {
            loop {
                spawner.sleep(sleep_ms).await;
                let Some(me) = watch.upgrade() else { return };
                me.tick();
            }
        }));
        Host(inner)
    }

    /// The schema version and revision, for the SDK handshake.
    pub fn schema(&self) -> (u32, u32) {
        (SCHEMA_VERSION, SCHEMA_REVISION)
    }

    /// Run the watchdog and deadlines once (the background task does this
    /// every `watchdog_ms`).
    pub fn tick(&self) {
        self.0.tick();
    }
}

impl Inner {
    pub(crate) fn now(&self) -> Millis {
        self.deps.clock.now_ms()
    }

    pub(crate) fn profile(&self) -> Option<Profile> {
        self.cfg.profile.clone()
    }

    pub(crate) fn slot(&self, id: &SessionId) -> Option<Arc<Slot>> {
        lock(&self.state).sessions.get(id).cloned()
    }

    /// Hand one input to a session's loop; its outputs go to the outbox.
    pub(crate) fn feed(self: &Arc<Self>, slot: &Arc<Slot>, input: LoopInput) -> Vec<Output> {
        if slot.failed.load(SeqCst) && !matches!(input, LoopInput::Tick | LoopInput::Rename(_)) {
            return vec![Output::Refused(harness_loop::Refusal::SessionFailed)];
        }
        let now = self.now();
        slot.last_progress.store(now, SeqCst);
        let boom = slot.inject_panic.swap(false, SeqCst);
        let res = {
            let mut lp = lock(&slot.lp);
            let res = catch_unwind(AssertUnwindSafe(|| {
                if boom {
                    panic!("injected panic");
                }
                lp.handle(now, input)
            }));
            // Into the outbox before the loop is let go, so the outbox
            // holds every output in the order the loop made it.
            if let Ok(outs) = &res {
                self.web.logged(&slot.id, outs);
                lock(&slot.outbox).extend(outs.iter().cloned());
            }
            res
        };
        match res {
            Ok(outs) => outs,
            Err(p) => {
                self.panicked(slot, panic_text(p));
                Vec::new()
            }
        }
    }

    /// Feed, then persist and dispatch.
    pub(crate) async fn apply(self: &Arc<Self>, slot: &Arc<Slot>, input: LoopInput) -> Vec<Output> {
        let outs = self.feed(slot, input);
        self.flush(slot).await;
        outs
    }

    /// The resolved history of a session: a fork's parent prefix, then its own.
    pub(crate) fn history<'a>(
        self: &'a Arc<Self>,
        meta: &'a SessionMeta,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, HostError>> {
        Box::pin(async move {
            let mut own = Vec::new();
            loop {
                let after = own.last().map_or(0, |e: &SessionEvent| e.seq);
                let page = self.deps.store.read(&meta.id, after, 1024).await?;
                if page.is_empty() {
                    break;
                }
                own.extend(page);
            }
            let Some((parent, _)) = &meta.forked_from else {
                return Ok(own);
            };
            let metas = self.deps.store.list_meta(None).await?;
            let Some(pm) = metas.into_iter().find(|m| &m.id == parent) else {
                return Ok(own);
            };
            let parent_events = self.history(&pm).await?;
            Ok(harness_log::resolve_fork(&parent_events, &own))
        })
    }

    pub(crate) fn side_effect(self: &Arc<Self>, slot: &Arc<Slot>, o: Output) {
        // A failed session starts no work: what its loop asked for before
        // the fault is given up with it.
        let starts = matches!(
            o,
            Output::Request { .. } | Output::RunTool { .. } | Output::Resolve { .. }
        );
        if starts && slot.failed.load(SeqCst) {
            return;
        }
        match o {
            Output::Delta(d) => slot.hub.delta(&d),
            Output::Request { step, request } => self.start_model(slot, step, request),
            Output::CancelRequest(step) => {
                if let Some(t) = lock(&slot.tokens).remove(&step) {
                    t.cancel();
                }
            }
            Output::RunTool { call, spec } => self.run_tool(slot, call, spec),
            Output::Resolve { call, spec } => self.resolve_call(slot, call, spec),
            Output::CancelTool(call) => {
                // A command the call is waiting on is asked to stop.
                if let Some(t) = self.shell.first() {
                    t.cancel(&slot.id, &call);
                }
                lock(&self.state)
                    .client_calls
                    .remove(&(slot.id.clone(), call));
            }
            Output::Event(_) | Output::Refused(_) | Output::Idle => {}
        }
    }

    fn start_model(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        step: StepId,
        request: harness_log::ModelRequest,
    ) {
        let token = CancelToken::new();
        let gen = {
            // Under the lock `stop_work` takes the tokens with: a session
            // that failed starts no stream, and one that fails after this
            // finds the token and cancels it.
            let mut tokens = lock(&slot.tokens);
            if slot.failed.load(SeqCst) {
                return;
            }
            tokens.insert(step.clone(), token.clone());
            slot.gen.fetch_add(1, SeqCst) + 1
        };
        let hang = slot.inject_hang.swap(false, SeqCst);
        let (me, s, model) = (self.clone(), slot.clone(), self.deps.model.clone());
        // A request that has nothing more to deliver is no longer open: its
        // token goes, unless a retry already put its own under the step.
        let settle = |s: &Slot, step: &StepId, token: &CancelToken| {
            let mut tokens = lock(&s.tokens);
            if tokens.get(step).is_some_and(|t| t.same(token)) {
                tokens.remove(step);
            }
        };
        let task = async move {
            if hang {
                std::future::pending::<()>().await;
            }
            let mut stream = model.stream(request, token.clone());
            while let Some(item) = next(&mut stream).await {
                if token.is_cancelled() || s.gen.load(SeqCst) != gen {
                    return;
                }
                let this = step.clone();
                let (input, last) = match item {
                    Ok(event) => {
                        let last = matches!(event, ModelEvent::Done { .. });
                        (LoopInput::Model { step: this, event }, last)
                    }
                    Err(error) => (LoopInput::ModelError { step: this, error }, true),
                };
                if last {
                    settle(&s, &step, &token);
                }
                me.apply(&s, input).await;
                if last {
                    return;
                }
            }
            settle(&s, &step, &token);
            if !token.is_cancelled() && s.gen.load(SeqCst) == gen {
                let mut error = ErrorInfo::new("model.ended", "The model stream ended early.");
                error.transient = true;
                me.apply(&s, LoopInput::ModelError { step, error }).await;
            }
        };
        let h = self.deps.executor.run(slot.id.clone(), Box::pin(task));
        lock(&self.state).handles.push(h);
    }

    fn run_tool(self: &Arc<Self>, slot: &Arc<Slot>, call: ToolCall, spec: ToolSpec) {
        match spec.kind {
            ToolKind::Client => {
                // An app that read the call from the log may have answered
                // already: its result goes to the loop and nothing is sent.
                if self.open_client_call(slot, &call.call) {
                    return;
                }
                // A result that comes from here on is taken as it comes; the
                // app may still be asked once more, and a second answer is
                // late.
                if !self.deps.clients.is_connected(&slot.app) {
                    self.feed(slot, LoopInput::ClientGone);
                    return;
                }
                let (me, s) = (self.clone(), slot.clone());
                let fut = self.deps.clients.invoke(&slot.app, &slot.id, &call);
                self.deps.spawner.spawn(Box::pin(async move {
                    if fut.await.is_err() {
                        me.apply(&s, LoopInput::ClientGone).await;
                    }
                }));
            }
            _ => {
                let tool = match lock(&slot.registry)
                    .get(&spec.name)
                    .map(|e| e.handler.clone())
                {
                    Some(Handler::Engine(t)) => t,
                    _ => return,
                };
                if let Some(done) = self.recheck(slot, &call.call, &spec) {
                    let output = crate::kits::refused(done);
                    self.feed(
                        slot,
                        LoopInput::Tool {
                            call: call.call,
                            output,
                        },
                    );
                    return;
                }
                let ctx = self.tool_ctx(slot, &call);
                let (me, s) = (self.clone(), slot.clone());
                let task = async move {
                    // A purge stops the run where it waits: it writes no
                    // more, and has no result.
                    let run = CatchUnwind(Box::pin(tool.call(&call.input, &ctx)));
                    let Some(out) = s.tools.work(run).await else {
                        return;
                    };
                    let output = match out {
                        Ok(o) => o,
                        Err(m) => {
                            let msg =
                                format!("{} failed inside the host and did not finish.", call.tool);
                            let mut d = harness_tools::ToolDone::error("tool.panic", &msg);
                            d.content.push(Block::text(m));
                            harness_tools::ToolOutput::Done(d)
                        }
                    };
                    me.apply(
                        &s,
                        LoopInput::Tool {
                            call: call.call.clone(),
                            output,
                        },
                    )
                    .await;
                };
                let h = self.deps.executor.run(slot.id.clone(), Box::pin(task));
                lock(&self.state).handles.push(h);
            }
        }
    }

    /// A fresh session id: the clock and a counter, skipping every id the
    /// store already holds. The counter restarts with the host, so without
    /// that check a restarted host could mint an id a second time.
    pub(crate) async fn new_id(&self) -> Result<SessionId, HostError> {
        if lock(&self.minted).is_none() {
            let metas = self.deps.store.list_meta(None).await?;
            let known: BTreeSet<SessionId> = metas.into_iter().map(|m| m.id).collect();
            lock(&self.minted).get_or_insert(known);
        }
        let mut minted = lock(&self.minted);
        let seen = minted.get_or_insert_with(BTreeSet::new);
        loop {
            let n = self.ids.fetch_add(1, SeqCst) + 1;
            let id = SessionId::new(format!("ses_{}_{n:04}", self.now()));
            if seen.insert(id.clone()) {
                return Ok(id);
            }
        }
    }
}
