// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session's `Attachments` folder (rule 26 of the files doc): every
//! attachment of the session that has text, read only, by the same read
//! tools with the same paging, caps and messages. Each session's folder
//! is a store of its own, so one session never sees another's.

use super::docs::{DocText, DocumentReader};
use super::kinds::{kind_of, Kind};
use super::kit::Shared;
use super::{FileSystem, FsResult, MemoryFs, Place, Version};
use harness_core::block::attachment_names;
use harness_core::future::BoxFuture;
use harness_core::{AppId, Attachment, Block, SessionId};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The folder's label.
pub const LABEL: &str = "Attachments";

/// The folder's id, which is also its grant scope's id.
pub fn folder_id(session: &SessionId) -> String {
    format!("attachments:{session}")
}

/// The folder as a linked folder, for the root listing.
pub(crate) fn linked(session: &SessionId) -> super::Linked {
    super::Linked {
        id: folder_id(session),
        label: LABEL.into(),
        read_only: true,
    }
}

/// Whether `path` names the `Attachments` folder or a place in it.
pub(crate) fn names_it(path: &str) -> bool {
    let head = path.trim().split(['/', '\\']).next().unwrap_or("");
    head.eq_ignore_ascii_case(LABEL)
}

/// Gives an attached document's text, already extracted, as its text.
struct AsGiven(Arc<MemoryFs>);

impl DocumentReader for AsGiven {
    fn kinds(&self) -> Vec<String> {
        [
            "pdf", "docx", "doc", "odt", "rtf", "epub", "xlsx", "xls", "ods", "pptx", "ppt", "odp",
        ]
        .map(String::from)
        .to_vec()
    }

    fn extract<'a>(&'a self, at: &'a Place, _: &'a Version) -> BoxFuture<'a, FsResult<DocText>> {
        Box::pin(async move {
            let opened = self.0.open(at, usize::MAX).await?;
            let kind = match kind_of(at.name()) {
                Kind::Document(word) => word,
                _ => "document",
            };
            Ok(DocText {
                text: opened.text,
                kind: kind.into(),
                units: 0,
                blank: Vec::new(),
                cut: false,
            })
        })
    }
}

/// One session's attachments.
pub(crate) struct Attached {
    id: String,
    /// Every attachment so far, without its text: names count them all.
    all: Vec<Attachment>,
    store: Arc<MemoryFs>,
    /// The tools' state over the store.
    pub shared: Arc<Shared>,
    apps: BTreeSet<AppId>,
    /// Some attachment has text.
    pub any: bool,
}

impl Attached {
    pub(crate) fn new(session: &SessionId) -> Self {
        let store = Arc::new(MemoryFs::new());
        let reader: Arc<dyn DocumentReader> = Arc::new(AsGiven(store.clone()));
        let fs: Arc<dyn FileSystem> = store.clone();
        Self {
            id: folder_id(session),
            all: Vec::new(),
            shared: Shared::over(fs, Some(reader)),
            store,
            apps: BTreeSet::new(),
            any: false,
        }
    }

    /// Note the attachments of a message, in order.
    pub(crate) fn add(&mut self, blocks: &[Block]) {
        let before = self.all.len();
        let new: Vec<&Attachment> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Attachment(a) => Some(a),
                _ => None,
            })
            .collect();
        for a in &new {
            self.all.push(Attachment {
                text: None,
                ..(*a).clone()
            });
        }
        let refs: Vec<&Attachment> = self.all.iter().collect();
        let names = attachment_names(&refs);
        for (a, name) in new.iter().zip(&names[before..]) {
            if let Some(text) = &a.text {
                self.store.put(&self.id, name, text);
                self.any = true;
            }
        }
    }

    /// The tools' state, with the folder linked for `app`.
    pub(crate) fn for_app(&mut self, app: &AppId) -> Arc<Shared> {
        if self.apps.insert(app.clone()) {
            self.store.link(app.as_str(), &self.id, LABEL, true);
        }
        self.shared.clone()
    }
}
