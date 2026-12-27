// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`FilesKit`]: the eight files tools over one [`FileSystem`], and what
//! they share between calls: the places each call resolved, what each
//! session read, and the session's attachments.

use super::docs::{DocCache, DocumentReader};
use super::seen::Seen;
use super::tools::{FilesTool, Held};
use super::FileSystem;
use harness_core::future::BoxFuture;
use harness_core::kits::{kit_spec, FILES_SPECS};
use harness_core::{AppId, CallId, Event, SessionClass, SessionEvent, SessionId, ToolOutcome};
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::collections::{HashMap, VecDeque};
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
}

impl Shared {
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
        let shared = Arc::new(Shared {
            fs,
            reader,
            held: Mutex::new(VecDeque::new()),
            seen: Mutex::new(HashMap::new()),
            docs: Mutex::new(DocCache::default()),
        });
        Arc::new(Self { shared })
    }

    /// The document reader.
    pub fn reader(&self) -> Option<&Arc<dyn DocumentReader>> {
        self.shared.reader.as_ref()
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

    /// Rebuild what the session has seen from its log (rule 14.8 of the
    /// files doc). Safe to call again: it starts over.
    pub fn load(&self, session: &SessionId, log: &[SessionEvent]) {
        let mut seen = Seen::default();
        let mut tools: HashMap<&CallId, &str> = HashMap::new();
        for e in log {
            match &e.event {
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
    }

    /// Drop the state of purged sessions.
    pub fn forget_sessions(&self, sessions: &[SessionId]) {
        let mut all = self.shared.seen.lock().unwrap_or_else(|e| e.into_inner());
        for s in sessions {
            all.remove(s);
        }
        drop(all);
        self.shared.docs().clear();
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

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
