// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`FilesKit`]: the eight files tools over one [`FileSystem`], and what
//! they share between calls: the places each call resolved, what each
//! session read, and the session's attachments.

use super::attach::Attached;
use super::docs::{DocCache, DocumentReader};
use super::path::Place;
use super::seen::Seen;
use super::tools::{FilesTool, Held};
use super::FileSystem;
use harness_core::future::BoxFuture;
use harness_core::kits::{kit_spec, FILES_SPECS};
use harness_core::{
    AppId, Block, CallId, Event, SessionClass, SessionEvent, SessionId, ToolOutcome, Value,
};
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// What the tools of one kit share.
pub(crate) struct Shared {
    /// The service.
    pub fs: Arc<dyn FileSystem>,
    /// The document reader, if the device has one.
    pub reader: Option<Arc<dyn DocumentReader>>,
    /// What `access` resolved, for the call's run.
    pub held: Mutex<VecDeque<Held>>,
    /// What each session saw.
    pub seen: Mutex<HashMap<SessionId, Seen>>,
    /// Documents read as text, newest last.
    pub docs: Mutex<DocCache>,
    /// Each session's attachments.
    pub attached: Mutex<HashMap<SessionId, Attached>>,
    /// Extra base names each session's change tools refuse.
    pub protect: Mutex<HashMap<SessionId, Vec<String>>>,
}

impl Shared {
    pub(crate) fn over(
        fs: Arc<dyn FileSystem>,
        reader: Option<Arc<dyn DocumentReader>>,
    ) -> Arc<Self> {
        Arc::new(Shared {
            fs,
            reader,
            held: Mutex::new(VecDeque::new()),
            seen: Mutex::new(HashMap::new()),
            docs: Mutex::new(DocCache::default()),
            attached: Mutex::new(HashMap::new()),
            protect: Mutex::new(HashMap::new()),
        })
    }

    fn attachments(&self) -> MutexGuard<'_, HashMap<SessionId, Attached>> {
        self.attached.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The tools' state over the session's `Attachments` folder, linked
    /// for `app`, when some attachment of the session has text.
    pub(crate) fn attached_for(&self, session: &SessionId, app: &AppId) -> Option<Arc<Shared>> {
        let mut all = self.attachments();
        all.get_mut(session)
            .filter(|a| a.any)
            .map(|a| a.for_app(app))
    }

    /// Whether some attachment of the session has text.
    pub(crate) fn has_attached(&self, session: &SessionId) -> bool {
        self.attachments().get(session).is_some_and(|a| a.any)
    }

    /// Whether a change tool of the session leaves `p` alone: the root,
    /// a protected name, or a name the session was told to protect.
    pub(crate) fn kept(&self, session: &SessionId, p: &Place) -> bool {
        if p.protected() || p.path.is_empty() {
            return true;
        }
        let all = self.protect.lock().unwrap_or_else(|e| e.into_inner());
        all.get(session)
            .is_some_and(|names| names.iter().any(|n| n.eq_ignore_ascii_case(p.name())))
    }

    pub(crate) fn held(&self) -> MutexGuard<'_, VecDeque<Held>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Run `f` over the session's seen map.
    pub(crate) fn seen<T>(&self, session: &SessionId, f: impl FnOnce(&mut Seen) -> T) -> T {
        let mut all = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(session.clone()).or_default())
    }

    pub(crate) fn docs(&self) -> MutexGuard<'_, DocCache> {
        self.docs.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The files kit over the person's linked folders.
pub struct FilesKit {
    shared: Arc<Shared>,
    /// Raised when a session's first attachment with text came: its read
    /// tools are offered from then on.
    revision: AtomicU64,
}

impl FilesKit {
    /// A kit over a file service, with no document reader.
    pub fn new(fs: Arc<dyn FileSystem>) -> Arc<Self> {
        Self::made_with(fs, None)
    }

    /// The same, with a document reader.
    pub fn with_reader(fs: Arc<dyn FileSystem>, reader: Arc<dyn DocumentReader>) -> Arc<Self> {
        Self::made_with(fs, Some(reader))
    }

    fn made_with(fs: Arc<dyn FileSystem>, reader: Option<Arc<dyn DocumentReader>>) -> Arc<Self> {
        let shared = Shared::over(fs, reader);
        let revision = AtomicU64::new(2);
        Arc::new(Self { shared, revision })
    }

    /// The document reader.
    pub fn reader(&self) -> Option<Arc<dyn DocumentReader>> {
        self.shared.reader.clone()
    }

    /// The eight tools, in the specs' order, for any session.
    pub fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        self.made()
    }

    fn made(&self) -> Vec<Arc<dyn Tool>> {
        FILES_SPECS
            .iter()
            .filter_map(|s| kit_spec(s.name))
            .map(|spec| Arc::new(FilesTool::new(spec, self.shared.clone())) as Arc<dyn Tool>)
            .collect()
    }

    /// Rebuild what the session has seen and what is attached to it,
    /// from its log (rules 14.8 and 26.3 of the files doc). Safe to call
    /// again: it starts over.
    pub fn load(&self, session: &SessionId, log: &[SessionEvent]) {
        let mut seen = Seen::default();
        let mut attached = Attached::new(session);
        let mut tools: HashMap<&CallId, &str> = HashMap::new();
        for e in log {
            match &e.event {
                Event::User(u) => attached.add(&u.content),
                Event::ToolCall(c) => {
                    tools.insert(&c.call, c.tool.as_str());
                }
                Event::ToolResult(r) if r.outcome == ToolOutcome::Ok => {
                    if let (Some(tool), Some(meta)) = (tools.get(&r.call), &r.meta) {
                        seen.replay(tool, meta);
                    }
                }
                _ => {}
            }
        }
        self.shared
            .seen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.clone(), seen);
        self.shared.attachments().insert(session.clone(), attached);
    }

    /// Note the attachments of a message just logged.
    pub fn attached(&self, session: &SessionId, blocks: &[Block]) {
        let mut all = self.shared.attachments();
        let mine = all
            .entry(session.clone())
            .or_insert_with(|| Attached::new(session));
        let before = mine.any;
        mine.add(blocks);
        if mine.any && !before {
            self.revision.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Whether the session has an attachment that is read on demand.
    pub fn has_attachments(&self, session: &SessionId) -> bool {
        self.shared.has_attached(session)
    }

    /// Drop the state of purged sessions.
    pub fn forget_sessions(&self, sessions: &[SessionId]) {
        let mut all = self.shared.seen.lock().unwrap_or_else(|e| e.into_inner());
        for s in sessions {
            all.remove(s);
        }
        drop(all);
        let mut attached = self.shared.attachments();
        for s in sessions {
            attached.remove(s);
        }
        drop(attached);
        let mut protect = self
            .shared
            .protect
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for s in sessions {
            protect.remove(s);
        }
        drop(protect);
        self.shared.docs().clear();
    }

    /// Extra file names the change tools refuse with `files.protected`
    /// in `session`, compared without ASCII case against the base name.
    pub fn protect(&self, session: &SessionId, names: &[String]) {
        let mut all = self
            .shared
            .protect
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let kept = all.entry(session.clone()).or_default();
        for n in names {
            if !kept.iter().any(|k| k.eq_ignore_ascii_case(n)) {
                kept.push(n.clone());
            }
        }
    }

    /// The person undid a change: what the session saw of the places its
    /// result `meta` names (`path`, and `to` for a move) no longer holds.
    pub fn undone(&self, session: &SessionId, meta: &Value) {
        let scope = meta.get("scope").cloned().unwrap_or(Value::Null);
        let places = ["path", "to"].map(|k| meta.get(k).cloned());
        self.shared.seen(session, |seen| {
            for path in places.into_iter().flatten() {
                let at = Value::object([("scope", scope.clone()), ("path", path)]);
                seen.replay("trash_path", &at);
            }
        });
    }

    /// The service.
    pub fn fs(&self) -> &Arc<dyn FileSystem> {
        &self.shared.fs
    }
}

impl Kit for FilesKit {
    fn name(&self) -> &'static str {
        "files"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.made()
    }

    fn open(&self, session: &SessionId, _: Option<&SessionId>, log: &[SessionEvent]) {
        self.load(session, log);
    }

    /// The changes kept to undo go, and what the sessions saw.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.forget_sessions(sessions);
            let kept = self.shared.fs.forget(sessions).await;
            kept.map_err(|e| format!("{}: {}", e.code, e.message))
        })
    }

    fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
