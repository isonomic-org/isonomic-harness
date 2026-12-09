// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `FileSystem::reversible_at`: a change at a place the service cannot
//! undo (a file over the size it keeps, say) asks as one that cannot be
//! undone, and keeps no pre-image; changes elsewhere in the folder are as
//! before, and a service that does not answer keeps the folder's answer.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::files::{
    files_kit, ChangeId, Entry, FileSystem, FsResult, Hit, Linked, MemoryFs, Place,
};
use harness_tools::{Tool, ToolCtx, ToolOutput};
use std::sync::Arc;

/// The memory store, except that it keeps nothing for `big.bin`.
struct KeepsSmall(MemoryFs);

impl FileSystem for KeepsSmall {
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
    fn search<'a>(
        &'a self,
        at: &'a Place,
        q: &'a str,
        text: bool,
    ) -> BoxFuture<'a, FsResult<Vec<Hit>>> {
        self.0.search(at, q, text)
    }
    fn write<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        append: bool,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.0.write(at, text, append, by)
    }
    fn rename<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.0.rename(from, to, by)
    }
    fn trash<'a>(&'a self, at: &'a Place, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        self.0.trash(at, by)
    }
    fn undo<'a>(&'a self, app: &'a AppId, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        self.0.undo(app, by)
    }
    fn reversible(&self, folder: &str) -> bool {
        self.0.reversible(folder)
    }
    fn reversible_at(&self, at: &Place) -> bool {
        at.path != "big.bin" && self.0.reversible(&at.folder)
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, FsResult<()>> {
        self.0.forget(sessions)
    }
}

fn poll<T>(f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut f = f;
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("the memory store is ready at once"),
    }
}

fn cx(call: &str) -> ToolCtx {
    ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from(call),
        now: 0,
        child: None,
        result_cap: None,
    }
}

fn args<const N: usize>(pairs: [(&str, &str); N]) -> Value {
    Value::object(pairs.map(|(k, v)| (k, Value::from(v))))
}

fn tools(fs: Arc<dyn FileSystem>) -> Vec<Arc<dyn Tool>> {
    files_kit(fs)
}

fn find<'a>(tools: &'a [Arc<dyn Tool>], name: &str) -> &'a Arc<dyn Tool> {
    tools.iter().find(|t| t.spec().name == name).unwrap()
}

fn memory() -> MemoryFs {
    let fs = MemoryFs::new();
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "one\n");
    fs
}

#[test]
fn a_change_the_service_cannot_undo_asks_as_one_and_keeps_no_pre_image() {
    let t = tools(Arc::new(KeepsSmall(memory())));
    let write = find(&t, "write_file");
    let big = args([("path", "Design/big.bin"), ("text", "large")]);
    let a = poll(write.access(&big, &cx("c1")).unwrap()).unwrap();
    assert!(!a.reversible, "the big file cannot be undone");
    let ToolOutput::Done(done) = poll(write.call(&big, &cx("c1"))) else {
        panic!("a write is done")
    };
    let meta = done.meta.expect("meta");
    assert!(meta.get("pre_image").is_none(), "{meta:?}");
    // Elsewhere in the folder, as before.
    let small = args([("path", "Design/notes.md"), ("text", "two\n")]);
    let a = poll(write.access(&small, &cx("c2")).unwrap()).unwrap();
    assert!(a.reversible);
    let ToolOutput::Done(done) = poll(write.call(&small, &cx("c2"))) else {
        panic!("a write is done")
    };
    assert!(done.meta.expect("meta").get("pre_image").is_some());
    // A move counts every place it touches.
    let mv = find(&t, "move_path");
    let into = args([("from", "Design/notes.md"), ("to", "Design/big.bin")]);
    let a = poll(mv.access(&into, &cx("c3")).unwrap()).unwrap();
    assert!(!a.reversible);
}

#[test]
fn a_service_that_does_not_answer_keeps_the_folders_answer() {
    let fs = Arc::new(memory());
    let t = tools(fs.clone());
    let write = find(&t, "write_file");
    let big = args([("path", "Design/big.bin"), ("text", "large")]);
    assert!(
        poll(write.access(&big, &cx("c1")).unwrap())
            .unwrap()
            .reversible
    );
    fs.irreversible("f1");
    assert!(
        !poll(write.access(&big, &cx("c2")).unwrap())
            .unwrap()
            .reversible
    );
}

/// The memory store, keeping what a change replaced only for files of at
/// most 10 bytes as they are when asked.
struct BySize(MemoryFs);

impl BySize {
    fn size(&self, at: &Place) -> usize {
        let files = self.0.snapshot(&at.folder);
        let found = files.iter().find(|(p, _)| *p == at.path);
        found.and_then(|(_, t)| t.as_ref()).map_or(0, String::len)
    }
}

impl FileSystem for BySize {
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
    fn search<'a>(
        &'a self,
        at: &'a Place,
        q: &'a str,
        text: bool,
    ) -> BoxFuture<'a, FsResult<Vec<Hit>>> {
        self.0.search(at, q, text)
    }
    fn write<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        append: bool,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.0.write(at, text, append, by)
    }
    fn rename<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.0.rename(from, to, by)
    }
    fn trash<'a>(&'a self, at: &'a Place, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        self.0.trash(at, by)
    }
    fn undo<'a>(&'a self, app: &'a AppId, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        self.0.undo(app, by)
    }
    fn reversible(&self, folder: &str) -> bool {
        self.0.reversible(folder)
    }
    fn reversible_at(&self, at: &Place) -> bool {
        self.size(at) <= 10
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, FsResult<()>> {
        self.0.forget(sessions)
    }
}

/// `tool` at `input`: whether its access said undoable, and whether its
/// result kept a pre-image.
fn asked_and_kept(t: &Arc<dyn Tool>, input: &Value, call: &str) -> (bool, bool) {
    let a = poll(t.access(input, &cx(call)).unwrap()).unwrap();
    let ToolOutput::Done(done) = poll(t.call(input, &cx(call))) else {
        panic!("done")
    };
    assert!(done.error.is_none(), "{:?}", done.error);
    let kept = done.meta.expect("meta").get("pre_image").is_some();
    (a.reversible, kept)
}

#[test]
fn the_result_says_what_the_approval_said_whatever_the_change_did() {
    let fs = memory();
    fs.put("f1", "large.md", &"y".repeat(31));
    fs.put("f1", "small.md", "s");
    fs.put("f1", "gone.md", &"g".repeat(20));
    let t = tools(Arc::new(BySize(fs)));
    let write = find(&t, "write_file");
    // A large file written small: not undoable, before or after.
    let shrink = args([("path", "Design/large.md"), ("text", "x")]);
    assert_eq!(asked_and_kept(write, &shrink, "c1"), (false, false));
    // A small file written large: undoable as asked, its pre-image kept.
    let grow = args([("path", "Design/small.md"), ("text", &"z".repeat(40))]);
    assert_eq!(asked_and_kept(write, &grow, "c2"), (true, true));
    // An edit and a trash ask about the place too.
    let edit = args([
        ("path", "Design/notes.md"),
        ("find", "one"),
        ("replace", "1"),
    ]);
    assert_eq!(
        asked_and_kept(find(&t, "edit_file"), &edit, "c3"),
        (true, true)
    );
    let trash = args([("path", "Design/gone.md")]);
    assert_eq!(
        asked_and_kept(find(&t, "trash_path"), &trash, "c4"),
        (false, false)
    );
}
