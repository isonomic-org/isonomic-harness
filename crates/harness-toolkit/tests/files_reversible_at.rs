// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `FileSystem::reversible_at`: a change at a place the service cannot
//! undo (a file over the size it keeps, say) asks as one that cannot be
//! undone, and keeps no pre-image; changes elsewhere in the folder are as
//! before, and a service that does not answer keeps the folder's answer.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::files::{
    ChangeId, Entry, FileSystem, FilesKit, FsResult, Hit, Linked, MemoryFs, Place,
};
use harness_tools::{Tool, ToolCtx, ToolOutput};
use std::sync::Arc;

/// The memory store, except that it keeps nothing for `big.log`.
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
    #[allow(deprecated)]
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
        expect: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.0.write(at, text, append, expect, by)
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
        at.path != "big.log" && self.0.reversible(&at.folder)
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
        turn: None,
        asker: None,
        approved: false,
    }
}

fn args<const N: usize>(pairs: [(&str, &str); N]) -> Value {
    Value::object(pairs.map(|(k, v)| (k, Value::from(v))))
}

fn tools(fs: Arc<dyn FileSystem>) -> Vec<Arc<dyn Tool>> {
    FilesKit::new(fs).tools()
}

fn find<'a>(tools: &'a [Arc<dyn Tool>], name: &str) -> &'a Arc<dyn Tool> {
    tools.iter().find(|t| t.spec().name == name).unwrap()
}

/// Read a file in full, as a replace needs first.
fn read(tools: &[Arc<dyn Tool>], path: &str) {
    let t = find(tools, "read_file");
    let input = args([("path", path)]);
    let c = cx(&format!("read {path}"));
    poll(t.access(&input, &c).unwrap()).unwrap();
    let ToolOutput::Done(done) = poll(t.call(&input, &c)) else {
        panic!("done")
    };
    assert!(done.error.is_none(), "{:?}", done.error);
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
    let big = args([("path", "Design/big.log"), ("text", "large")]);
    let a = poll(write.access(&big, &cx("c1")).unwrap()).unwrap();
    assert!(!a.reversible, "the big file cannot be undone");
    let ToolOutput::Done(done) = poll(write.call(&big, &cx("c1"))) else {
        panic!("a write is done")
    };
    let meta = done.meta.expect("meta");
    assert!(meta.get("pre_image").is_none(), "{meta:?}");
    // Elsewhere in the folder, as before.
    read(&t, "Design/notes.md");
    let small = args([("path", "Design/notes.md"), ("text", "two\n")]);
    let a = poll(write.access(&small, &cx("c2")).unwrap()).unwrap();
    assert!(a.reversible);
    let ToolOutput::Done(done) = poll(write.call(&small, &cx("c2"))) else {
        panic!("a write is done")
    };
    assert!(done.meta.expect("meta").get("pre_image").is_some());
    // A move counts every place it touches.
    let mv = find(&t, "move_path");
    let into = args([("from", "Design/notes.md"), ("to", "Design/big.log")]);
    let a = poll(mv.access(&into, &cx("c3")).unwrap()).unwrap();
    assert!(!a.reversible);
}

#[test]
fn a_service_that_does_not_answer_keeps_the_folders_answer() {
    let fs = Arc::new(memory());
    let t = tools(fs.clone());
    let write = find(&t, "write_file");
    let big = args([("path", "Design/big.log"), ("text", "large")]);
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
    #[allow(deprecated)]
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
        expect: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.0.write(at, text, append, expect, by)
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
    read(&t, "Design/large.md");
    read(&t, "Design/small.md");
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

/// Keeps what a change replaced only for files of at most 10 bytes, and
/// learns each call's own answer at the change itself: a change told it
/// can be undone, at a place it can no longer keep, is refused.
struct Told {
    fs: BySize,
    seen: std::sync::Mutex<Vec<(String, bool)>>,
}

impl FileSystem for Told {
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
        self.fs.read(at, max)
    }
    #[allow(deprecated)]
    fn search<'a>(
        &'a self,
        at: &'a Place,
        q: &'a str,
        text: bool,
    ) -> BoxFuture<'a, FsResult<Vec<Hit>>> {
        self.fs.search(at, q, text)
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
    fn write_with<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        append: bool,
        expect: Option<&'a str>,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        self.seen.lock().unwrap().push((by.call.to_string(), keep));
        if keep && !self.fs.reversible_at(at) {
            return Box::pin(async {
                Err(harness_toolkit::files::FsError::new(
                    "files.changed",
                    "The file grew past what can be kept; read it again.",
                ))
            });
        }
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
    fn reversible_at(&self, at: &Place) -> bool {
        self.fs.reversible_at(at)
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, FsResult<()>> {
        self.fs.forget(sessions)
    }
}

#[test]
fn each_change_is_told_its_own_calls_answer() {
    let fs = memory();
    fs.put("f1", "shared.md", "small");
    let told = Arc::new(Told {
        fs: BySize(fs),
        seen: std::sync::Mutex::new(Vec::new()),
    });
    let t = tools(told.clone());
    let write = find(&t, "write_file");
    // Appends, so no read is needed before them.
    let input = args([
        ("path", "Design/shared.md"),
        ("text", "new"),
        ("append", "true"),
    ]);
    // B asks while the file is small: it can be undone.
    let b = poll(write.access(&input, &cx("cB")).unwrap()).unwrap();
    assert!(b.reversible);
    // Another session's change makes it large.
    told.fs.0.put("f1", "shared.md", &"L".repeat(40));
    // A asks now: it cannot.
    let a = poll(write.access(&input, &cx("cA")).unwrap()).unwrap();
    assert!(!a.reversible);
    // B runs first, told its own "can be undone": the service cannot keep
    // a file this size any more, so it refuses B instead of running an
    // unkept change B's approval promised could be undone.
    let ToolOutput::Done(done_b) = poll(write.call(&input, &cx("cB"))) else {
        panic!("done")
    };
    assert_eq!(
        done_b.error.map(|e| e.code).as_deref(),
        Some("files.changed")
    );
    // A runs, told its own "cannot be undone": written, no pre-image.
    let ToolOutput::Done(done_a) = poll(write.call(&input, &cx("cA"))) else {
        panic!("done")
    };
    assert!(done_a.error.is_none());
    assert!(done_a.meta.expect("meta").get("pre_image").is_none());
    let seen = told.seen.lock().unwrap().clone();
    assert_eq!(seen, [("cB".to_string(), true), ("cA".to_string(), false)]);
}
