// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Memory in the host. The host alone decides who reads and changes
//! memory: what a session may do (from the app's grant, its kind, the
//! session's class and its preset), the block each turn's context
//! carries, the memory tools' checks ([`crate::memory_tools`]), and the
//! text a request's references stand for when it goes to the model.
//!
//! What a session may do is worked out again at every turn and every
//! call, from the grant as it is then: turning memory off stops every read
//! and write at once.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use crate::{MemoryGrant, UserMemory};
use harness_core::*;
use harness_log::recall::{memory_refs, resolve_memory, withhold_memory, RefText, RefTexts};
use harness_log::ModelRequest;
use harness_loop::{MemoryAccess, Placed};
use harness_memory::block;
use harness_memory::policy::{memory_state, StateInputs};
use harness_memory::sensitive::SensitiveClassifier;
use harness_memory::{errors, MemoryKit, MemoryResolver, MemoryStore, Origin, Place, Resolved};
use harness_policy::memory::{writable, FORGET, TOOLS, WRITE};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// What the host keeps of one session for memory.
#[derive(Clone, Debug)]
pub(crate) struct SessionMemory {
    pub(crate) app: AppId,
    /// The session's agent: its preset, within the app.
    pub(crate) agent: PresetId,
    /// The app is a View: it never reads the user's memory.
    pub(crate) view: bool,
    pub(crate) class: SessionClass,
    /// The model of the step whose call is starting; the preset's at
    /// first.
    pub(crate) model: String,
    /// The memory tools the preset offers.
    pub(crate) tools: Vec<String>,
    /// The block's token budget on the session's profile.
    pub(crate) budget: u64,
    /// The person's messages, for the evidence rule.
    pub(crate) said: Vec<SessionEvent>,
    /// The session read memory it may not change: it writes none.
    pub(crate) read_shared: bool,
    /// Memories the session's log shows it read before the host last
    /// started, not yet checked for [`SessionMemory::read_shared`].
    pub(crate) seen: Vec<MemoryId>,
    /// The session held untrusted content when its latest call started.
    pub(crate) untrusted: bool,
    /// The `memory_write` calls that failed in the turn of the call
    /// that is starting, since the last that saved.
    pub(crate) failed: u32,
}

impl SessionMemory {
    /// What the session may do under `grant`; `None` when memory is off.
    pub(crate) fn access(&self, grant: Option<MemoryGrant>) -> Option<MemoryAccess> {
        let grant = grant?;
        let mut read = Vec::new();
        if grant.user != UserMemory::None && !self.view {
            read.push(Place::user());
        }
        if grant.app {
            // The app's own memory, and its agent's notes within it.
            read.push(Place::app(self.app.as_str(), None));
            read.push(Place::agent_of(self.app.as_str(), self.agent.as_str()));
        }
        if read.is_empty() {
            return None;
        }
        let mut write = writable(&self.class, &read);
        if grant.user != UserMemory::ReadWrite {
            write.retain(|p| p.scope != MemoryScope::User);
        }
        let mut tools = self.tools.clone();
        if write.is_empty() {
            tools.retain(|t| t != WRITE && t != FORGET);
        }
        Some(MemoryAccess {
            app: self.app.clone(),
            container: None,
            agent: grant
                .app
                .then(|| format!("{}/{}", self.app.as_str(), self.agent.as_str())),
            read,
            write,
            tools,
            search_limit: harness_memory::SEARCH_LIMIT,
        })
    }
}

/// The host's memory: the memory kit's parts, and what it keeps per
/// session.
pub(crate) struct Recall {
    store: Arc<dyn MemoryStore>,
    resolver: Option<Arc<dyn MemoryResolver>>,
    classifier: Arc<dyn SensitiveClassifier>,
    sessions: Mutex<BTreeMap<SessionId, SessionMemory>>,
}

impl Recall {
    /// The host's memory, over the first memory kit among `kits`.
    pub(crate) fn find(kits: &[Arc<dyn harness_tools::Kit>]) -> Option<Arc<Self>> {
        let kit = kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<MemoryKit>())?;
        Some(Arc::new(Self {
            store: kit.store().clone(),
            resolver: kit.resolver().cloned(),
            classifier: kit.classifier().clone(),
            sessions: Mutex::default(),
        }))
    }

    pub(crate) fn store(&self) -> &Arc<dyn MemoryStore> {
        &self.store
    }

    /// The person's switches, when the memory kit has them.
    pub(crate) fn resolver(&self) -> Option<&Arc<dyn MemoryResolver>> {
        self.resolver.as_ref()
    }

    pub(crate) fn classifier(&self) -> &Arc<dyn SensitiveClassifier> {
        &self.classifier
    }

    pub(crate) fn session(&self, id: &SessionId) -> Option<SessionMemory> {
        lock(&self.sessions).get(id).cloned()
    }

    fn open(&self, id: &SessionId, mut memory: SessionMemory) {
        let mut all = lock(&self.sessions);
        if let Some(had) = all.get(id) {
            memory.said = had.said.clone();
            memory.read_shared |= had.read_shared;
            memory.seen = had.seen.clone();
            memory.untrusted = had.untrusted;
        }
        all.insert(id.clone(), memory);
    }

    /// A session was opened with this log: the person's messages so far,
    /// and the memories it read, to check before its next change.
    pub(crate) fn opened(&self, id: &SessionId, log: &[SessionEvent]) {
        if let Some(m) = lock(&self.sessions).get_mut(id) {
            m.said = log
                .iter()
                .filter(|e| &e.session == id && heard(e))
                .cloned()
                .collect();
            m.seen = seen_in(id, log);
        }
    }

    /// The memories of `id`'s log were checked.
    pub(crate) fn checked(&self, id: &SessionId) {
        if let Some(m) = lock(&self.sessions).get_mut(id) {
            m.seen.clear();
        }
    }

    /// A turn started or the person sent a message, now in the log.
    pub(crate) fn heard(&self, e: &SessionEvent) {
        if !heard(e) {
            return;
        }
        if let Some(m) = lock(&self.sessions).get_mut(&e.session) {
            m.said.push(e.clone());
            let over = m.said.len().saturating_sub(4 * harness_memory::SAID_KEPT);
            m.said.drain(..over);
        }
    }

    /// The seq of the `turn.start` of the session's latest turn: the open
    /// one while a call of it runs.
    pub(crate) fn open_turn(&self, id: &SessionId) -> Option<Seq> {
        let all = lock(&self.sessions);
        let said = &all.get(id)?.said;
        let start = said
            .iter()
            .rev()
            .find(|e| matches!(e.event, Event::TurnStart(_)));
        start.map(|e| e.seq)
    }

    /// The session's flags, failed saves and step model as its next call
    /// starts.
    pub(crate) fn set_state(
        &self,
        id: &SessionId,
        untrusted: bool,
        failed: u32,
        model: Option<String>,
    ) {
        if let Some(m) = lock(&self.sessions).get_mut(id) {
            m.untrusted = untrusted;
            m.failed = failed;
            m.model = model.unwrap_or_else(|| m.model.clone());
        }
    }

    /// Whether the session held untrusted content when its call started.
    pub(crate) fn untrusted(&self, id: &SessionId) -> bool {
        lock(&self.sessions).get(id).is_some_and(|m| m.untrusted)
    }

    /// The saves that failed in the turn of the call that is starting.
    pub(crate) fn failures(&self, id: &SessionId) -> u32 {
        lock(&self.sessions).get(id).map_or(0, |m| m.failed)
    }

    /// Used, withheld or off for `memory` on `model` (rule MEM-08), by
    /// the person's switches as they are now: off without `access` (the
    /// grant), when paused or outside a conversation; withheld from a
    /// remote model the person did not allow. A host without the switches
    /// answers as [`harness_memory::Switches::default`].
    pub(crate) fn state(
        &self,
        memory: &SessionMemory,
        access: Option<&MemoryAccess>,
        model: &str,
    ) -> MemoryPolicy {
        let mut switches = match &self.resolver {
            Some(r) => r.switches(&memory.app),
            None => harness_memory::Switches::default(),
        };
        switches.granted &= access.is_some();
        memory_state(&StateInputs {
            enabled: true,
            session_off: false,
            switches,
            class: memory.class.clone(),
            model: model.to_owned(),
        })
    }

    /// The session read memory it may not change.
    pub(crate) fn read_shared(&self, id: &SessionId) {
        if let Some(m) = lock(&self.sessions).get_mut(id) {
            m.read_shared = true;
        }
    }

    pub(crate) fn drop_sessions(&self, ids: &[SessionId]) {
        lock(&self.sessions).retain(|id, _| !ids.contains(id));
    }
}

/// The `memory_write` results of `turn` in `events` that failed since the
/// last that saved; an answer that the text is already kept counts as
/// neither.
pub(crate) fn failed_saves(events: &[SessionEvent], turn: Option<&TurnId>) -> u32 {
    let mut writes = std::collections::BTreeSet::new();
    let mut failed = 0;
    for e in events.iter().filter(|e| e.turn.as_ref() == turn) {
        match &e.event {
            Event::ToolCall(c) if c.tool == harness_policy::memory::WRITE => {
                writes.insert(c.call.clone());
            }
            Event::ToolResult(r) if writes.contains(&r.call) => {
                let already = harness_log::export::redact::kept_as(r).is_some();
                match r.outcome {
                    ToolOutcome::Ok if !already => failed = 0,
                    ToolOutcome::Ok => {}
                    _ => failed += 1,
                }
            }
            _ => {}
        }
    }
    failed
}

/// What the evidence rule reads: the person's messages and their turns'
/// causes.
fn heard(e: &SessionEvent) -> bool {
    matches!(e.event, Event::User(_) | Event::TurnStart(_))
}

/// The memories `id`'s log shows it read: those placed in its context and
/// those its searches found, less the ones it changed itself (a session
/// changes only memory it may write).
fn seen_in(id: &SessionId, log: &[SessionEvent]) -> Vec<MemoryId> {
    let mut seen = std::collections::BTreeSet::new();
    let mut own = std::collections::BTreeSet::new();
    for e in log.iter().filter(|e| &e.session == id) {
        match &e.event {
            Event::System(s) => seen.extend(s.memory.iter().map(|m| m.id.clone())),
            Event::ToolResult(r) => seen.extend(r.content.iter().filter_map(|b| match b {
                Block::MemoryRef(m) => Some(m.id.clone()),
                _ => None,
            })),
            Event::Memory(m) => {
                own.insert(m.reference.id.clone());
            }
            _ => {}
        }
    }
    seen.into_iter().filter(|m| !own.contains(m)).collect()
}

/// What each reference stands for, as `resolver` answers: text, gone, or
/// changed. A store that fails gives `Err` with its sentence.
pub async fn resolve_refs(
    resolver: &dyn MemoryResolver,
    refs: &[MemoryRef],
) -> Result<RefTexts, String> {
    let mut out = RefTexts::new();
    for r in refs {
        let text = match resolver.resolve(r).await {
            Ok(Resolved::Text { text, at }) => RefText::Saved { text, at },
            Ok(Resolved::Deleted) => RefText::Deleted,
            Err(e) if e.code == errors::HASH_MISMATCH => RefText::Changed,
            Err(e) => return Err(e.message),
        };
        out.insert(r, text);
    }
    Ok(out)
}

impl Inner {
    /// The host's memory, when it has the memory kit.
    pub(crate) fn recall(&self) -> Option<&Arc<Recall>> {
        self.recall.as_ref()
    }

    /// `cfg` with the session's memory, when the preset turns memory on
    /// and the host has the memory kit: the memory tools the grant allows,
    /// and what the loop checks a change against. Memory off for the app
    /// leaves the tools out; each turn then records the policy `off`. A
    /// session created with memory off (`off`) has no memory at all.
    pub(crate) fn with_memory(
        &self,
        mut cfg: harness_loop::Config,
        app: &AppId,
        session: &SessionId,
        (view, off): (bool, bool),
    ) -> harness_loop::Config {
        let Some(recall) = self.recall() else {
            return cfg;
        };
        if !cfg.preset.memory.enabled || off {
            return cfg;
        }
        let memory = SessionMemory {
            app: app.clone(),
            agent: cfg.preset.reference.id.clone(),
            view,
            class: cfg.preset.class.clone(),
            model: cfg.preset.model.id.clone(),
            tools: cfg.preset.memory.tools.clone(),
            budget: block::budget(cfg.profile.as_ref()),
            said: Vec::new(),
            read_shared: false,
            seen: Vec::new(),
            untrusted: false,
            failed: 0,
        };
        let access = memory.access(self.deps.scopes.memory_grant(app));
        // Earlier conversations are the app's own: offered to every
        // interactive session with memory, whatever the grant.
        let past = (memory.class == SessionClass::Interactive)
            .then(|| harness_core::kits::memory::SESSION_SEARCH.to_owned());
        recall.open(session, memory);
        if access.is_none() && past.is_none() {
            return cfg;
        }
        let mut named: Vec<String> = cfg.tools.iter().map(|t| t.name.clone()).collect();
        named.extend(access.iter().flat_map(|a| a.tools.iter().cloned()));
        named.extend(past);
        let read = cfg
            .tools
            .iter()
            .any(|t| t.name == harness_core::kits::runtime::RESULT_READ);
        let find = cfg
            .tools
            .iter()
            .any(|t| t.name == harness_core::kits::runtime::FIND_TOOL);
        let specs = self
            .registry_for(&cfg.preset, (app, session), &named)
            .specs();
        cfg.tools = crate::offer::listed(specs, read, find);
        cfg.offer_display();
        cfg.memory = access;
        cfg
    }

    /// The memory a new turn's context carries. The block is built once,
    /// at the session's first turn, within the profile's budget, from
    /// every shelf the session reads; again only after a summary
    /// compaction, or when the person revised an entry it shows. Any
    /// other turn carries no reference: the model still reads the block
    /// placed. `off` when memory is off for the app now; `None` for a
    /// session without memory.
    pub(crate) async fn place_memory(&self, slot: &Slot) -> Option<Placed> {
        let recall = self.recall()?;
        let memory = recall.session(&slot.id)?;
        let access = memory.access(self.deps.scopes.memory_grant(&slot.app));
        let nothing = |policy| Placed {
            refs: Vec::new(),
            policy,
            more: 0,
            layout: None,
            changed: false,
        };
        match recall.state(&memory, access.as_ref(), &memory.model) {
            MemoryPolicy::Used => {}
            other => return Some(nothing(other)),
        }
        let access = access?;
        let store = recall.store();
        let before = harness_log::memory::placed(lock(&slot.lp).events());
        let changed = match &before {
            None => false,
            Some(refs) => {
                let mut by_person = false;
                for r in refs {
                    let now = store.revisions(&r.id).await.pop();
                    by_person |= now.is_some_and(|m| {
                        m.reference.revision != r.revision && m.origin == Origin::Person
                    });
                }
                if !by_person {
                    return Some(nothing(MemoryPolicy::Used));
                }
                true
            }
        };
        let mut all = Vec::new();
        for place in &access.read {
            all.extend(store.list(place).await);
        }
        let (entries, notes): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|m| m.place.scope != MemoryScope::Agent);
        let search = access
            .tools
            .iter()
            .any(|t| t == harness_policy::memory::SEARCH);
        let est = |t: &str| {
            harness_log::tokens::to_tokens(harness_log::tokens::text_twelfths(
                t,
                Default::default(),
            ))
        };
        let mut built = block::build(&entries, &notes, memory.budget, search, &est);
        if !search {
            // The "more" line names memory_search; without it, none.
            built.layout.more = 0;
        }
        let all: Vec<_> = entries.iter().chain(&notes).collect();
        let shown = |r: &MemoryRef| all.iter().find(|m| m.reference.id == r.id).copied();
        if built
            .refs
            .iter()
            .filter_map(shown)
            .any(|m| !access.writes(&m.place))
        {
            recall.read_shared(&slot.id);
        }
        let ids: Vec<MemoryId> = built.refs.iter().map(|r| r.id.clone()).collect();
        if before.is_none() {
            store.touch(&ids, self.now()).await;
        }
        Some(Placed {
            more: built.layout.more as usize,
            refs: built.refs,
            policy: MemoryPolicy::Used,
            layout: Some(built.layout),
            changed,
        })
    }

    /// `request` with its references turned into the memories' text, when
    /// the host can resolve them and memory is used for the request's
    /// model now; withheld or off, every reference is withheld and the
    /// resolver is not asked. A revision that no longer matches its hash,
    /// or a store that fails, is an error: never silent text.
    pub(crate) async fn resolve_request(
        &self,
        slot: &Slot,
        mut request: ModelRequest,
    ) -> Result<ModelRequest, ErrorInfo> {
        let Some(recall) = self.recall() else {
            return Ok(request);
        };
        let refs = memory_refs(&request);
        if refs.is_empty() {
            return Ok(request);
        }
        let used = recall.session(&slot.id).map(|m| {
            let access = m.access(self.deps.scopes.memory_grant(&slot.app));
            recall.state(&m, access.as_ref(), &request.model)
        });
        if used.is_some_and(|p| p != MemoryPolicy::Used) {
            withhold_memory(&mut request);
            return Ok(request);
        }
        let Some(resolver) = recall.resolver.clone() else {
            return Ok(request);
        };
        let texts = match resolve_refs(resolver.as_ref(), &refs).await {
            Ok(t) => t,
            Err(why) => {
                let mut e = ErrorInfo::new("memory.unavailable", why);
                e.transient = true;
                return Err(e);
            }
        };
        match resolve_memory(&mut request, &texts) {
            Ok(()) => Ok(request),
            Err(e) => Err(ErrorInfo::new("memory.changed", e.to_string())),
        }
    }
}

/// Whether `tool` is one of the memory tools.
pub(crate) fn is_memory_tool(tool: &str) -> bool {
    TOOLS.contains(&tool)
}

/// Whether the caller is a View: it never reads the user's memory.
pub(crate) fn is_view(caller: &crate::Caller) -> bool {
    matches!(
        caller.scope,
        crate::types::Scope::App {
            kind: crate::types::AppKind::View,
            ..
        }
    )
}

/// Whether the log's session started with memory off.
pub(crate) fn off(events: &[SessionEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(&e.event, Event::SessionStart(s) if s.memory_off))
}
