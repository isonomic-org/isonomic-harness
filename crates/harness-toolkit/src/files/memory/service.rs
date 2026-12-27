// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`MemoryFs`] as the files service: every call is ready at once.

use super::super::{
    Change, ChangeId, Entry, FileSystem, Findings, FsResult, Hit, Linked, Opened, Place, Query,
    Version, Window, WriteOpts,
};
use super::MemoryFs;
use harness_core::future::{ready, BoxFuture};
use harness_core::{AppId, SessionId};

/// The options of the first write calls.
fn opts(append: bool, expect: Option<&str>, keep: bool) -> WriteOpts {
    WriteOpts {
        append,
        keep,
        expect: expect.map(str::to_owned),
        ..WriteOpts::default()
    }
}

impl FileSystem for MemoryFs {
    fn open<'a>(&'a self, at: &'a Place, max: usize) -> BoxFuture<'a, FsResult<Opened>> {
        ready(self.open_now(at, max))
    }

    fn read_window<'a>(
        &'a self,
        at: &'a Place,
        first: usize,
        max_lines: usize,
        max_bytes: usize,
    ) -> BoxFuture<'a, FsResult<Window>> {
        ready(self.read_window_now(at, first, max_lines, max_bytes))
    }

    fn version<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Option<Version>>> {
        ready(self.version_now(at))
    }

    fn find<'a>(&'a self, at: &'a Place, q: &'a Query<'a>) -> BoxFuture<'a, FsResult<Findings>> {
        Box::pin(self.find_now(at, q))
    }

    fn write_if<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        opts: &'a WriteOpts,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<Version>> {
        ready(self.write_now(at, text, opts, by))
    }

    fn undo_check<'a>(&'a self, app: &'a AppId, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        ready(self.undo_check_now(app, by))
    }

    fn undo_keep<'a>(
        &'a self,
        app: &'a AppId,
        by: &'a ChangeId,
        under: &'a ChangeId,
        overwrite: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        ready(self.undo_keep_now(app, by, under, overwrite))
    }

    fn linked(&self, app: &AppId) -> Vec<Linked> {
        self.state().links.get(app).cloned().unwrap_or_default()
    }

    fn stat<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Option<Entry>>> {
        ready(self.stat_now(at))
    }

    fn list<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Vec<Entry>>> {
        ready(self.list_now(at))
    }

    fn read<'a>(&'a self, at: &'a Place, max: usize) -> BoxFuture<'a, FsResult<String>> {
        ready(self.read_now(at, max))
    }

    fn search<'a>(
        &'a self,
        at: &'a Place,
        query: &'a str,
        text: bool,
    ) -> BoxFuture<'a, FsResult<Vec<Hit>>> {
        ready(self.search_now(at, query, text))
    }

    fn write<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        append: bool,
        expect: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        ready(
            self.write_now(at, text, &opts(append, expect, true), by)
                .map(drop),
        )
    }

    fn rename<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        ready(self.rename_now(from, to, by, true))
    }

    fn trash<'a>(&'a self, at: &'a Place, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        ready(self.trash_now(at, by, true))
    }

    fn write_with<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        append: bool,
        expect: Option<&'a str>,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        ready(
            self.write_now(at, text, &opts(append, expect, keep), by)
                .map(drop),
        )
    }

    fn rename_with<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        ready(self.rename_now(from, to, by, keep))
    }

    fn trash_with<'a>(
        &'a self,
        at: &'a Place,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        ready(self.trash_now(at, by, keep))
    }

    fn changes<'a>(
        &'a self,
        app: &'a AppId,
        session: &'a SessionId,
        max: usize,
    ) -> BoxFuture<'a, Vec<Change>> {
        ready(self.changes_now(app, session, max))
    }

    fn undo<'a>(&'a self, app: &'a AppId, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        ready(self.undo_now(app, by, false))
    }

    fn undo_with<'a>(
        &'a self,
        app: &'a AppId,
        by: &'a ChangeId,
        overwrite: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        ready(self.undo_now(app, by, overwrite))
    }

    fn reversible(&self, folder: &str) -> bool {
        !self.state().irreversible.iter().any(|f| f == folder)
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, FsResult<()>> {
        let mut s = self.state();
        // What was kept goes; the places stay, so an earlier change on
        // them is still not undone over a change nobody can undo now.
        for u in s
            .undo
            .iter_mut()
            .filter(|u| sessions.contains(&u.by.session))
        {
            u.nodes.clear();
            u.after.clear();
            u.made.clear();
            u.trash = None;
            u.forgotten = true;
        }
        ready(Ok(()))
    }
}
