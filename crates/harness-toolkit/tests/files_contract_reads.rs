// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `files::contract::run_reads`: a service that only reads passes it, and
//! fails the whole suite, which it is not meant to run.

use harness_core::future::BoxFuture;
use harness_core::{AppId, SessionId};
use harness_toolkit::files::contract::{run, run_reads, Bench};
use harness_toolkit::files::{
    ChangeId, Entry, FileSystem, FsError, FsResult, Hit, Linked, MemoryFs, Place,
};

/// The memory store, with every change refused.
#[derive(Default)]
struct ReadsOnly(MemoryFs);

fn refused<'a, T: Send + 'a>() -> BoxFuture<'a, FsResult<T>> {
    Box::pin(async { Err(FsError::new("files.read_only", "This service only reads.")) })
}

impl FileSystem for ReadsOnly {
    fn linked(&self, app: &AppId) -> Vec<Linked> {
        self.0.linked(app)
    }
    fn stat<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Option<Entry>>> {
        self.0.stat(at)
    }
    fn list<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Vec<Entry>>> {
        self.0.list(at)
    }
    fn read<'a>(&'a self, at: &'a Place, max: usize) -> BoxFuture<'a, FsResult<String>> {
        self.0.read(at, max)
    }
    #[allow(deprecated)]
    fn search<'a>(
        &'a self,
        at: &'a Place,
        query: &'a str,
        text: bool,
    ) -> BoxFuture<'a, FsResult<Vec<Hit>>> {
        self.0.search(at, query, text)
    }
    fn write<'a>(
        &'a self,
        _: &'a Place,
        _: &'a str,
        _: bool,
        _: Option<&'a str>,
        _: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        refused()
    }
    fn rename<'a>(
        &'a self,
        _: &'a Place,
        _: &'a Place,
        _: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        refused()
    }
    fn trash<'a>(&'a self, _: &'a Place, _: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        refused()
    }
    fn undo<'a>(&'a self, _: &'a AppId, _: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        refused()
    }
    fn reversible(&self, _: &str) -> bool {
        false
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, FsResult<()>> {
        self.0.forget(sessions)
    }
}

impl Bench for ReadsOnly {
    fn link(&self, app: &str, id: &str, label: &str, read_only: bool) {
        self.0.link(app, id, label, read_only);
    }
    fn unlink(&self, app: &str, id: &str) {
        self.0.unlink(app, id);
    }
    fn put(&self, folder: &str, path: &str, text: &str) {
        self.0.put(folder, path, text);
    }
    fn symlink(&self, folder: &str, path: &str, to: Option<(&str, &str)>) {
        self.0.symlink(folder, path, to);
    }
    fn snapshot(&self, folder: &str) -> Vec<(String, Option<String>)> {
        self.0.snapshot(folder)
    }
}

#[test]
fn a_service_that_only_reads_passes_the_reading_rows() {
    run_reads(ReadsOnly::default);
}

#[test]
fn the_memory_store_passes_the_reading_rows_too() {
    run_reads(MemoryFs::new);
}

#[test]
fn a_service_that_only_reads_does_not_pass_the_whole_suite() {
    let whole = std::panic::catch_unwind(|| run(ReadsOnly::default));
    assert!(whole.is_err());
}
