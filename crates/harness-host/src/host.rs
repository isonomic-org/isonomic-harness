// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host core: session slots, feeding the loop, and dispatch of model
//! requests and tools. Persist-then-publish and faults are in `flush`.

use crate::events::Hub;
use crate::exec::lock;
use crate::flush::panic_text;
use crate::traits::*;
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_log::SessionMeta;
use harness_loop::{Input as LoopInput, Output, Session};
use harness_policy::{Approvals, Meter};
use harness_tools::Registry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

/// Everything the engine supplies.
///
/// The fields `files`, `skills`, `web` and `exec` are deprecated (use
/// `kits`; they are removed in a later release): each stands for a kit
/// that `kits` now takes, and their kits come before those in `kits`.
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
    /// The kits (`docs/kits.md`): their tools, and what each keeps for a
    /// session. Each kit's tools are offered after the configuration's, in
    /// the kits' order.
    pub kits: Vec<Arc<dyn harness_tools::Kit>>,
    /// Where cut results are kept, for `result_read` (`docs/tools.md`).
    pub results: Arc<dyn harness_tools::ResultStore>,
    /// The person's linked folders, for the files kit; `None` registers no
    /// files tool.
    ///
    /// Deprecated: use `kits` (`harness_toolkit::FilesKit::new(fs)`);
    /// removed in a later release.
    #[deprecated(note = "register a kit")]
    pub files: Option<Arc<dyn harness_toolkit::files::FileSystem>>,
    /// The skill store (`docs/skills.md`); `None` offers no skills.
    ///
    /// Deprecated: use `kits` (`harness_skills::SkillsKit::new(store)`);
    /// removed in a later release.
    #[deprecated(note = "register a kit")]
    pub skills: Option<Arc<dyn harness_skills::SkillStore>>,
    /// The web and browser kits' services (`docs/kits-web.md`); each is
    /// optional.
    ///
    /// Deprecated: use `kits` (`harness_toolkit::WebKit` and
    /// `BrowserKit`); removed in a later release.
    #[deprecated(note = "register a kit")]
    pub web: crate::WebDeps,
    /// Where apps' presets are kept, so they outlast the host.
    pub presets: Arc<dyn crate::PresetStore>,
    /// Where commands run, for the shell kit (`docs/kits.md`); `None`
    /// registers no shell tool. The kit also needs `grants`.
    ///
    /// Deprecated: use `kits` (`harness_toolkit::ShellKit::new(exec,
    /// grants)`); removed in a later release.
    #[deprecated(note = "register a kit")]
    pub exec: Option<Arc<dyn harness_toolkit::shell::ExecBackend>>,
}

pub(crate) struct State {
    pub(crate) sessions: BTreeMap<SessionId, Arc<Slot>>,
    pub(crate) presets: BTreeMap<(Option<AppId>, PresetId), Vec<StoredPreset>>,
    /// The store's presets have been read into `presets`.
    pub(crate) presets_read: bool,
    /// Presets a version of which is being written to the store.
    pub(crate) presets_writing: BTreeSet<(Option<AppId>, PresetId)>,
    /// Apps whose presets are being removed from the store.
    pub(crate) presets_removing: BTreeSet<AppId>,
    /// Apps whose removal failed, or was dropped, while the store deleted
    /// their presets: they store none until a removal ends.
    pub(crate) presets_unremoved: BTreeSet<AppId>,
    /// How many times apps' presets have left the host, and the count at
    /// which each app's did: a session made from one read before is not
    /// kept.
    pub(crate) removals: u64,
    pub(crate) last_removal: BTreeMap<AppId, u64>,
    pub(crate) approvals: Approvals,
    // Approval, question and call ids are minted per session, so each
    // index is keyed by (session, id).
    pub(crate) decided: BTreeSet<(SessionId, ApprovalId)>,
    pub(crate) questions: BTreeSet<(SessionId, QuestionId)>,
    pub(crate) client_calls: BTreeSet<(SessionId, CallId)>,
    /// Shown components an action was taken for, from when it is taken,
    /// before the loop records it (a turn that runs queues it).
    pub(crate) acted: BTreeSet<(SessionId, CallId)>,
    /// What a person allowed for a session, tool by tool.
    pub(crate) session_allows: Vec<crate::allows::SessionAllow>,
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
    /// When each session's loop asked to be ticked again (a retry that
    /// waits), until its timer has ticked it.
    pub(crate) wakes: BTreeMap<SessionId, Millis>,
    /// File changes the person undid (`Host::undo_change`).
    pub(crate) undone: BTreeSet<(SessionId, CallId)>,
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
    /// This session's loop was rebuilt once after a host failure.
    pub(crate) resealed: AtomicBool,
    /// The session was purged: nothing more is saved or published.
    pub(crate) purged: AtomicBool,
    pub(crate) inject_panic: AtomicBool,
    pub(crate) inject_hang: AtomicBool,
    pub(crate) registry: Mutex<Registry>,
    /// Folder notices reserved by queued sends.
    pub(crate) note_notices: Mutex<BTreeSet<String>>,
    pub(crate) meter: Mutex<Meter>,
    /// The scope each resolved kit call touches, until it runs.
    pub(crate) scopes: Mutex<BTreeMap<CallId, harness_core::access::Scope>>,
    /// The largest kit result, from the capability table.
    pub(crate) result_cap: Option<usize>,
    /// The engine tool work running for the session; a purge ends it.
    pub(crate) tools: crate::running::Running,
    /// The engine tool calls still running, to stop them by.
    pub(crate) calls: Mutex<BTreeMap<CallId, crate::calls::Open>>,
    /// The captures that listen, to end them by.
    pub(crate) captures: Mutex<BTreeMap<CaptureId, CancelToken>>,
    /// The kits' revisions the offer was made at.
    pub(crate) revisions: Mutex<Vec<u64>>,
    /// Content bytes the results of the current step took.
    pub(crate) step_bytes: std::sync::atomic::AtomicUsize,
}

pub(crate) struct Inner {
    pub(crate) deps: Deps,
    pub(crate) cfg: HostConfig,
    pub(crate) state: Mutex<State>,
    pub(crate) ids: AtomicU64,
    /// Every session id in the store at first mint, and each one minted
    /// since; never reused, even after a purge.
    pub(crate) minted: Mutex<Option<BTreeSet<SessionId>>>,
    /// The kits: those of the deprecated fields, then `deps.kits`.
    pub(crate) kits: Vec<Arc<dyn harness_tools::Kit>>,
    pub(crate) site_policy: Mutex<crate::web::SitePolicy>,
    /// Memory, when one of the kits is the memory kit.
    pub(crate) recall: Option<Arc<crate::recall::Recall>>,
    /// Hearing and typing, when one of the kits is the senses kit.
    pub(crate) senses: Option<Arc<crate::captures::Senses>>,
    /// The engine stops: no capture starts any more.
    pub(crate) stopping: AtomicBool,
    /// Live output of commands, for the person's view.
    pub(crate) live: Arc<crate::process_feed::Live>,
    /// The person's marks on instruction files.
    pub(crate) notes: crate::notes::Trusts,
}

/// The host. Cheap to clone; every clone is the same host.
#[derive(Clone)]
pub struct Host(pub(crate) Arc<Inner>);

impl Host {
    /// Build the host over the engine's traits, with the built-in presets,
    /// and start the watchdog.
    ///
    /// # Panics
    ///
    /// When two kits have one name: [`Host::try_new`] answers that.
    pub fn new(deps: Deps, cfg: HostConfig) -> Self {
        match Self::try_new(deps, cfg) {
            Ok(host) => host,
            Err(e) => panic!("{e:?}"),
        }
    }

    /// A host, or `InvalidInput("kit name taken: <name>")` when two kits
    /// have one name, or with the text of a bad pattern in `deps.web.deny`.
    pub fn try_new(deps: Deps, cfg: HostConfig) -> Result<Self, HostError> {
        let kits = crate::kitset::kits(&deps);
        crate::kitset::check(&deps, &kits).map_err(HostError::InvalidInput)?;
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
            site_policy: Mutex::new(crate::web::SitePolicy::new(&deps, &kits)),
            deps,
            cfg,
            state: Mutex::new(State {
                sessions: BTreeMap::new(),
                presets,
                presets_read: false,
                presets_writing: BTreeSet::new(),
                presets_removing: BTreeSet::new(),
                presets_unremoved: BTreeSet::new(),
                removals: 0,
                last_removal: BTreeMap::new(),
                approvals: Approvals::new(),
                decided: BTreeSet::new(),
                questions: BTreeSet::new(),
                client_calls: BTreeSet::new(),
                acted: BTreeSet::new(),
                early: BTreeMap::new(),
                session_allows: Vec::new(),
                audit: Vec::new(),
                handles: Vec::new(),
                app_meters: BTreeMap::new(),
                purging: BTreeSet::new(),
                purges: 0,
                last_purge: BTreeMap::new(),
                unpurged: BTreeMap::new(),
                purge_waiters: Vec::new(),
                wakes: BTreeMap::new(),
                undone: BTreeSet::new(),
            }),
            ids: AtomicU64::new(0),
            minted: Mutex::new(None),
            recall: crate::recall::Recall::find(&kits),
            senses: crate::captures::Senses::find(&kits),
            stopping: AtomicBool::new(false),
            live: Arc::default(),
            notes: Default::default(),
            kits,
        });
        crate::process_feed::Live::start(&inner);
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
        Ok(Host(inner))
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
        // A capture runs beside a turn: what it hears is no sign that the
        // turn goes on.
        if !matches!(input, LoopInput::Capture(_)) {
            slot.last_progress.store(now, SeqCst);
        }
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
                self.heard(&slot.id, outs);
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
        self.notices_now();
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
            let Some(pm) = self.deps.store.get_meta(parent).await? else {
                return Ok(own);
            };
            let parent_events = self.history(&pm).await?;
            // A fork point missing from the parent's log is damage: the
            // fork is not loaded rather than given the whole parent.
            harness_log::resolve_fork(&parent_events, &own).map_err(|e| {
                let why = format!("The history of {} cannot be rebuilt: {e}.", meta.id);
                HostError::Store(harness_log::StoreError::Backend(why))
            })
        })
    }

    pub(crate) fn side_effect(self: &Arc<Self>, slot: &Arc<Slot>, o: Output) {
        // A failed session starts no work: what its loop asked for before
        // the fault is given up with it.
        let starts = matches!(
            o,
            Output::Request { .. }
                | Output::RunTool { .. }
                | Output::Resolve { .. }
                | Output::Deliver { .. }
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
                self.cancel_call(slot, &call);
                lock(&self.state)
                    .client_calls
                    .remove(&(slot.id.clone(), call));
            }
            Output::Capture(d) => slot.hub.capture(d),
            Output::StopListening {
                capture,
                cancel,
                focus,
            } => self.stop_listening(slot, capture, cancel, focus),
            Output::Deliver { capture, text, at } => self.deliver(slot, capture, text, at),
            Output::Report(r) => crate::wake::report(slot, r, None),
            Output::Wake { at } => crate::wake::wake(self, slot, at),
            Output::Event(_) | Output::Refused(_) | Output::Idle => {}
        }
    }

    fn run_tool(self: &Arc<Self>, slot: &Arc<Slot>, call: ToolCall, spec: ToolSpec) {
        if let Some(done) = self.denied_at_run(slot, &call, &spec) {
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
        match spec.kind {
            ToolKind::Client => {
                // An app that read the call from the log may have answered
                // already: its result goes to the loop and nothing is sent.
                if self.open_client_call(slot, &call.call) {
                    return;
                }
                // An app that read the call from the log and is asked too
                // may answer twice: the second answer is late.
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
            _ => self.run_engine(slot, call, spec),
        }
    }

    /// A fresh session id: the clock and a counter, skipping every id the
    /// store already holds. The counter restarts with the host, so without
    /// that check a restarted host could mint an id a second time.
    pub(crate) async fn new_id(&self) -> Result<SessionId, HostError> {
        if lock(&self.minted).is_none() {
            let metas = harness_log::all_meta(&*self.deps.store, None).await?;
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
