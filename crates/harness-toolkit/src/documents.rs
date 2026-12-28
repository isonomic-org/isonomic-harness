// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The documents kit (`docs/kits-documents.md`): `present_files` hands
//! finished files to the person, `artifact_write` keeps a titled document
//! beside the chat, `doc_convert` converts a document into a new file
//! beside it. The kit keeps, per session, the files presented this turn
//! and the artifacts written, which it rebuilds from the log on open.

mod artifact;
mod ledger;
mod present;

use crate::files::FileSystem;
use crate::services::ArtifactStore;
use harness_core::clock::Clock;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_tools::{Kit, Tool};
use ledger::Ledger;
use std::any::Any;
use std::sync::Arc;

pub use harness_core::attach::size_text;
pub use present::split_paths;

/// A refusal of a documents tool or of the converter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocError {
    /// One of [`harness_core::kits::documents_errors`], or a `files.*` code.
    pub code: &'static str,
    /// What the model reads.
    pub message: String,
}

impl DocError {
    /// An error with a code and a message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The documents kit.
pub struct DocumentsKit {
    fs: Arc<dyn FileSystem>,
    artifacts: Option<Arc<dyn ArtifactStore>>,
    #[allow(dead_code)]
    clock: Arc<dyn Clock>,
    ledger: Arc<Ledger>,
}

impl DocumentsKit {
    /// The kit over the linked folders, the artifact store, if any, and
    /// the clock.
    pub fn new(
        fs: Arc<dyn FileSystem>,
        artifacts: Option<Arc<dyn ArtifactStore>>,
        clock: Arc<dyn Clock>,
    ) -> Arc<Self> {
        Arc::new(Self {
            fs,
            artifacts,
            clock,
            ledger: Arc::default(),
        })
    }

    /// The tools. `artifact_write` is left out without an artifact store.
    pub fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        self.made()
    }

    fn made(&self) -> Vec<Arc<dyn Tool>> {
        let present = present::PresentTool::new(self.fs.clone(), self.ledger.clone());
        let mut tools: Vec<Arc<dyn Tool>> = vec![Arc::new(present)];
        if let Some(store) = &self.artifacts {
            let write = artifact::ArtifactTool::new(store.clone(), self.ledger.clone());
            tools.push(Arc::new(write));
        }
        tools
    }
}

impl Kit for DocumentsKit {
    fn name(&self) -> &'static str {
        "documents"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.made()
    }

    /// The session's artifacts, from its log.
    fn open(&self, session: &SessionId, _from: Option<&SessionId>, log: &[SessionEvent]) {
        self.ledger.open(session, log);
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        self.ledger.drop_sessions(sessions);
        harness_core::future::ready(Ok(()))
    }

    fn drop_sessions(&self, sessions: &[SessionId]) {
        self.ledger.drop_sessions(sessions);
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
