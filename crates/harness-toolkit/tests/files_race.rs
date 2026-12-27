// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `edit_file` against a change that lands between its read and its
//! write: the edit is refused with `files.changed` and the other change
//! stays. A service wraps the memory store and writes the file the moment
//! the edit has read it.

use harness_core::future::BoxFuture;
use harness_core::kits::files_errors as code;
use harness_core::*;
use harness_toolkit::files::contract::wait;
use harness_toolkit::files::{
    ChangeId, Entry, FileSystem, FilesKit, FsResult, Hit, Linked, MemoryFs, Place,
};
use harness_tools::{ToolCtx, ToolOutput};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The memory store, with another session's write right after a read.
struct Racing {
    fs: MemoryFs,
    race: AtomicBool,
}

impl FileSystem for Racing {
    fn linked(&self, app: &AppId) -> Vec<Linked> {
        self.fs.linked(app)
    }
    fn stat<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Option<Entry>>> {
        self.fs.stat(at)
    }
    fn list<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Vec<Entry>>> {
        self.fs.list(at)
    }
    fn read<'a>(&'a self, at: &'a Place, max: usize) -> BoxFuture<'a, FsResult<String>> {
        let read = wait(self.fs.read(at, max));
        if self.race.load(Ordering::SeqCst) {
            self.fs.put(&at.folder, &at.path, "one\ntwo, theirs\n");
        }
        Box::pin(std::future::ready(read))
    }
    #[allow(deprecated)]
    fn search<'a>(
        &'a self,
        at: &'a Place,
        query: &'a str,
        text: bool,
    ) -> BoxFuture<'a, FsResult<Vec<Hit>>> {
        self.fs.search(at, query, text)
    }
    fn write<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        append: bool,
        expect: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.fs.write(at, text, append, expect, by)
    }
    fn rename<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.fs.rename(from, to, by)
    }
    fn trash<'a>(&'a self, at: &'a Place, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        self.fs.trash(at, by)
    }
    fn undo<'a>(&'a self, app: &'a AppId, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        self.fs.undo(app, by)
    }
    fn reversible(&self, folder: &str) -> bool {
        self.fs.reversible(folder)
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, FsResult<()>> {
        self.fs.forget(sessions)
    }
}

fn edit(fs: &Arc<Racing>, call: &str) -> Result<String, String> {
    let tools = FilesKit::new(fs.clone()).tools();
    let t = tools.iter().find(|t| t.spec().name == "edit_file").unwrap();
    let input = Value::object([
        ("path", Value::from("Design/notes.md")),
        ("find", Value::from("two")),
        ("replace", Value::from("2")),
    ]);
    let cx = ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from(call),
        now: 0,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
    };
    wait(t.access(&input, &cx).unwrap()).map_err(|d| d.error.unwrap().code)?;
    match wait(t.call(&input, &cx)) {
        ToolOutput::Done(d) => match d.error {
            Some(e) => Err(format!("{}: {}", e.code, e.message)),
            None => Ok(format!("{:?}", d.content)),
        },
        ToolOutput::Ask(_) => panic!("files tools never ask"),
    }
}

#[test]
fn an_edit_racing_another_write_is_refused_and_loses_nothing() {
    let fs = Arc::new(Racing {
        fs: MemoryFs::new(),
        race: AtomicBool::new(true),
    });
    fs.fs.link("chat", "f1", "Design", false);
    fs.fs.put("f1", "notes.md", "one\ntwo\n");
    let refused = edit(&fs, "c1").unwrap_err();
    assert!(refused.starts_with(code::CHANGED), "{refused}");
    assert!(refused.contains("Read it again"), "{refused}");
    assert_eq!(
        fs.fs.get("f1", "notes.md").as_deref(),
        Some("one\ntwo, theirs\n")
    );
    // Without a race the same edit goes through, on what is there now.
    fs.race.store(false, Ordering::SeqCst);
    edit(&fs, "c2").expect("an edit with nothing in between");
    assert_eq!(
        fs.fs.get("f1", "notes.md").as_deref(),
        Some("one\n2, theirs\n")
    );
}
