// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`MemoryFs`] as the files service: every call is ready at once.

use super::super::{Change, ChangeId, Entry, FileSystem, FsResult, Hit, Linked, Place};
use super::MemoryFs;
use harness_core::future::{ready, BoxFuture};
use harness_core::{AppId, SessionId};

impl FileSystem for MemoryFs {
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
        ready(self.write_now(at, text, append, expect, by, true))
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
        ready(self.write_now(at, text, append, expect, by, keep))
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
