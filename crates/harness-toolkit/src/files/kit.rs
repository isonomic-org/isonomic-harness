// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`FilesKit`]: the eight files tools over one [`FileSystem`], and what
//! they share between calls: the places each call resolved, what each
//! session read, and the session's attachments.

use super::tools::{FilesTool, Held};
use super::FileSystem;
use harness_core::future::BoxFuture;
use harness_core::kits::{kit_spec, FILES_SPECS};
use harness_core::{AppId, SessionClass, SessionEvent, SessionId};
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

/// What the tools of one kit share.
pub(crate) struct Shared {
    /// The service.
    pub fs: Arc<dyn FileSystem>,
    /// What `access` resolved, for the call's run.
    pub held: Mutex<VecDeque<Held>>,
}

impl Shared {
    pub(crate) fn held(&self) -> MutexGuard<'_, VecDeque<Held>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The files kit over the person's linked folders.
pub struct FilesKit {
    shared: Arc<Shared>,
}

impl FilesKit {
    /// The kit over `fs`.
    pub fn new(fs: Arc<dyn FileSystem>) -> Arc<Self> {
        let shared = Arc::new(Shared {
            fs,
            held: Mutex::new(VecDeque::new()),
        });
        Arc::new(Self { shared })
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

    /// Rebuild what a session's log says it read and was given. Nothing
    /// is kept yet.
    pub fn load(&self, session: &SessionId, log: &[SessionEvent]) {
        let _ = (session, log);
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

    /// The changes kept to undo go.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let kept = self.shared.fs.forget(sessions).await;
            kept.map_err(|e| format!("{}: {}", e.code, e.message))
        })
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
