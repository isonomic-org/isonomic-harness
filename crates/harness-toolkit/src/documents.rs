// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The documents kit (`docs/kits-documents.md`): `present_files` hands
//! finished files to the person, `artifact_write` keeps a titled document
//! beside the chat, `doc_convert` converts a document into a new file
//! beside it. The kit keeps, per session, the files presented this turn
//! and the artifacts written, which it rebuilds from the log on open.

mod artifact;
pub mod contract;
mod convert;
mod fake;
mod ledger;
mod present;

use crate::files::{ChangeId, FileSystem, Place};
use crate::services::ArtifactStore;
use harness_core::clock::Clock;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_tools::{Kit, Tool};
use ledger::Ledger;
use std::any::Any;
use std::sync::Arc;

pub use convert::next_free_name;
pub use fake::FakeDocuments;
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

/// What a conversion made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Converted {
    /// The new file's size.
    pub bytes: u64,
    /// Its pages, when the converter counts them.
    pub pages: Option<u32>,
    /// The fonts it replaced, by name.
    pub fonts_replaced: Vec<String>,
}

/// Converts documents in a confined worker with no network. The engine
/// implements it. It sits beside `files::docs::DocumentReader`, which
/// stays the only reader.
pub trait DocumentConverter: Send + Sync {
    /// Whether the worker is installed.
    fn available(&self) -> bool;

    /// The sheet names of a workbook, in order; empty for any other file.
    fn sheets<'a>(&'a self, from: &'a Place) -> BoxFuture<'a, Result<Vec<String>, DocError>>;

    /// Convert `from` and create `to`; `to` must not exist. The change is
    /// kept under `by` so `FileSystem::undo` removes the new file. Errors:
    /// `documents.failed`, `documents.timeout`, `documents.too_large`, and
    /// the path errors as `files.*` codes.
    fn convert<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        format: &'a str,
        sheet: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, Result<Converted, DocError>>;

    /// Stop the work of one call. Called on cancel and at the time limit.
    fn kill(&self, session: &SessionId, call: &CallId);
}

/// The documents kit.
pub struct DocumentsKit {
    fs: Arc<dyn FileSystem>,
    converter: Option<Arc<dyn DocumentConverter>>,
    artifacts: Option<Arc<dyn ArtifactStore>>,
    clock: Arc<dyn Clock>,
    ledger: Arc<Ledger>,
}

impl DocumentsKit {
    /// The kit over the linked folders, the device's converter and the
    /// artifact store, each if any, and the clock.
    pub fn new(
        fs: Arc<dyn FileSystem>,
        converter: Option<Arc<dyn DocumentConverter>>,
        artifacts: Option<Arc<dyn ArtifactStore>>,
        clock: Arc<dyn Clock>,
    ) -> Arc<Self> {
        Arc::new(Self {
            fs,
            converter,
            artifacts,
            clock,
            ledger: Arc::default(),
        })
    }

    /// The three tools. `artifact_write` is left out without an artifact
    /// store; `doc_convert` without a converter answers that there is
    /// none.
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
        let convert =
            convert::ConvertTool::new(self.fs.clone(), self.converter.clone(), self.clock.clone());
        tools.push(Arc::new(convert));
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

    /// A stopped conversion is killed.
    fn stop(&self, session: &SessionId, call: &CallId) {
        if let Some(c) = &self.converter {
            c.kill(session, call);
        }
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
