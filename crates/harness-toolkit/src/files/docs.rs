// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Documents as text: the reader a device gives (PDF, documents, sheets,
//! slides), the fake, and the cache the kit keeps of what was read.

pub mod contract;

use super::{FsError, FsResult, Place, Version};
use harness_core::future::BoxFuture;
use harness_core::kits::files_errors as code;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

pub use contract::{run_reader, ReaderBench, Sample, READER_ROWS};

/// The largest document a reader takes, in bytes.
pub const DOC_MAX: u64 = 50 * 1024 * 1024;
/// Documents the kit keeps as text at most.
const CACHED: usize = 4;
/// Text the kit keeps in all, in bytes.
const CACHED_BYTES: usize = 8 * 1024 * 1024;

/// A document as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocText {
    /// The text, with the page, sheet and slide marks of the files doc.
    pub text: String,
    /// The word for the kind: "PDF", "document", "sheet", "slides".
    pub kind: String,
    /// Pages, sheets or slides; 0 when the kind has none.
    pub units: u32,
    /// Pages with under 20 characters of text, from 1.
    pub blank: Vec<u32>,
    /// The text was cut at 4 MiB.
    pub cut: bool,
}

/// Turns a document into text. The engine's implementation parses in a
/// confined worker with no network and no folder access, for at most 30
/// seconds. Errors: `files.no_reader`, `files.encrypted`,
/// `files.too_large` (over 50 MiB), `files.not_text` (does not parse, or
/// timed out; the message says which), and the path errors.
pub trait DocumentReader: Send + Sync {
    /// The extensions it reads, lower case, without the dot.
    fn kinds(&self) -> Vec<String>;
    /// The document at `at`, in its state `version`.
    fn extract<'a>(
        &'a self,
        at: &'a Place,
        version: &'a Version,
    ) -> BoxFuture<'a, FsResult<DocText>>;
}

/// Scripted texts by (folder, path).
type Script = HashMap<(String, String), FsResult<DocText>>;

/// The fake: scripted texts by folder and path, and a call counter.
pub struct FakeReader {
    kinds: Vec<String>,
    scripted: Mutex<(Script, usize)>,
}

impl FakeReader {
    /// A reader of these extensions.
    pub fn new(kinds: &[&str]) -> Self {
        Self {
            kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
            scripted: Mutex::new((HashMap::new(), 0)),
        }
    }

    /// What `extract` answers for a folder and path.
    pub fn script(&self, folder: &str, path: &str, doc: FsResult<DocText>) {
        let mut s = self.scripted.lock().unwrap_or_else(|e| e.into_inner());
        s.0.insert((folder.into(), path.into()), doc);
    }

    /// How many times `extract` was called.
    pub fn calls(&self) -> usize {
        self.scripted.lock().unwrap_or_else(|e| e.into_inner()).1
    }
}

impl DocumentReader for FakeReader {
    fn kinds(&self) -> Vec<String> {
        self.kinds.clone()
    }

    fn extract<'a>(&'a self, at: &'a Place, _: &'a Version) -> BoxFuture<'a, FsResult<DocText>> {
        let mut s = self.scripted.lock().unwrap_or_else(|e| e.into_inner());
        s.1 += 1;
        let found = s.0.get(&(at.folder.clone(), at.path.clone())).cloned();
        let answer = found.unwrap_or_else(|| {
            Err(FsError::new(
                code::NOT_FOUND,
                format!("Nothing is at {}.", at.logical()),
            ))
        });
        harness_core::future::ready(answer)
    }
}

/// Documents read as text, by folder, path and version.
#[derive(Default)]
pub(crate) struct DocCache {
    kept: VecDeque<((String, String, Version), DocText)>,
}

impl DocCache {
    pub(crate) fn get(&self, at: &Place, v: &Version) -> Option<DocText> {
        let key = (at.folder.clone(), at.path.clone(), v.clone());
        self.kept
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, d)| d.clone())
    }

    pub(crate) fn put(&mut self, at: &Place, v: &Version, doc: DocText) {
        self.kept
            .retain(|(k, _)| !(k.0 == at.folder && k.1 == at.path));
        self.kept
            .push_back(((at.folder.clone(), at.path.clone(), v.clone()), doc));
        while self.kept.len() > CACHED
            || self.kept.iter().map(|(_, d)| d.text.len()).sum::<usize>() > CACHED_BYTES
        {
            if self.kept.pop_front().is_none() {
                break;
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.kept.clear();
    }
}
