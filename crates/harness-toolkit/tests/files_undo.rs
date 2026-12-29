// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `undo_change`: a chat undoes a change it made. Access picks the change
//! and the call undoes exactly that one; a change that cannot be undone
//! now is refused at access, without asking.

// A refusal at access is a whole `ToolDone`, as the tool gives it.
#![allow(clippy::result_large_err)]

use harness_core::access::Access;
use harness_core::future::BoxFuture;
use harness_core::kits::files_errors as code;
use harness_core::*;
use harness_toolkit::files::{FilesKit, MemoryFs};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

fn poll<T>(f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut f = f;
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("the memory store is ready at once"),
    }
}

struct Kit {
    fs: Arc<MemoryFs>,
    tools: Vec<Arc<dyn Tool>>,
}

fn kit() -> Kit {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "one\ntwo\n");
    fs.put("f1", "icons/a.svg", "<svg/>");
    Kit {
        tools: FilesKit::new(fs.clone()).tools(),
        fs,
    }
}

fn cx(session: &str, app: &str, call: &str, cap: Option<usize>) -> ToolCtx {
    ToolCtx {
        session: SessionId::from(session),
        app: AppId::from(app),
        call: CallId::from(call),
        now: 0,
        child: None,
        result_cap: cap,
        turn: None,
        asker: None,
        approved: false,
    }
}

fn args<const N: usize>(pairs: [(&str, &str); N]) -> Value {
    Value::object(pairs.map(|(k, v)| (k, Value::from(v))))
}

/// Access, then the call, as the host runs an allowed call.
fn run(k: &Kit, name: &str, input: Value, c: &ToolCtx) -> Result<(Access, ToolDone), ToolDone> {
    let t = k.tools.iter().find(|t| t.spec().name == name).unwrap();
    let access = poll(t.access(&input, c).expect("a files tool resolves"))?;
    let ToolOutput::Done(done) = poll(t.call(&input, c)) else {
        panic!("files tools never ask from the call")
    };
    Ok((access, done))
}

fn write(k: &Kit, session: &str, call: &str, path: &str, text: &str) {
    // A replace needs the whole file read first.
    let r = cx(session, "chat", &format!("{call}_read"), None);
    let _ = run(k, "read_file", args([("path", path)]), &r);
    let c = cx(session, "chat", call, None);
    let (_, done) = run(k, "write_file", args([("path", path), ("text", text)]), &c).unwrap();
    assert!(done.error.is_none(), "{done:?}");
}

fn undo(k: &Kit, session: &str, call: &str, path: &str) -> Result<(Access, ToolDone), ToolDone> {
    let c = cx(session, "chat", call, None);
    run(k, "undo_change", args([("path", path)]), &c)
}

fn text(done: &ToolDone) -> String {
    match done.content.first() {
        Some(Block::Text { text }) => text.clone(),
        other => format!("{other:?}"),
    }
}

fn code_of(r: Result<(Access, ToolDone), ToolDone>) -> String {
    let refused = r.expect_err("refused at access");
    refused.error.expect("an error").code
}

fn undid(done: &ToolDone) -> Option<String> {
    let meta = done.meta.as_ref()?;
    meta.get("undid").and_then(Value::as_str).map(str::to_owned)
}

#[test]
fn a_write_is_undone_and_the_folder_is_as_before() {
    let k = kit();
    let before = k.fs.snapshot("f1");
    write(&k, "s1", "c1", "Design/notes.md", "changed\n");
    write(&k, "s1", "c2", "Design/new/b.md", "b");
    let (access, done) = undo(&k, "s1", "c3", "Design/notes.md").unwrap();
    assert!(!access.reversible, "there is no redo");
    assert_eq!(access.remember, Remember::Once);
    assert_eq!(access.scope.id, "f1");
    let items: Vec<(&str, &str)> = access
        .preview
        .iter()
        .map(|i| (i.label.as_str(), i.value.as_str()))
        .collect();
    assert_eq!(
        items,
        [
            ("Undo", "Edit of Design/notes.md"),
            ("Restores", "Design/notes.md as it was before")
        ]
    );
    assert_eq!(
        text(&done),
        "Undid the edit of Design/notes.md; it is as it was before."
    );
    assert_eq!(undid(&done).as_deref(), Some("c1"));
    let meta = done.meta.as_ref().unwrap();
    assert_eq!(meta.get("scope").and_then(Value::as_str), Some("f1"));
    assert_eq!(meta.get("backend").and_then(Value::as_str), Some("host"));
    assert_eq!(
        meta.get("path").and_then(Value::as_str),
        Some("Design/notes.md")
    );
    assert!(meta.get("pre_image").is_none());
    // A folder path finds the latest change under it.
    let (access, done) = undo(&k, "s1", "c4", "Design/new").unwrap();
    assert_eq!(access.preview[0].value, "Creation of Design/new/b.md");
    assert_eq!(
        access.preview[1].value,
        "Design/new/b.md removed (it did not exist)"
    );
    assert_eq!(undid(&done).as_deref(), Some("c2"));
    assert_eq!(k.fs.snapshot("f1"), before);
}

#[test]
fn an_empty_path_undoes_the_latest_then_the_one_before() {
    let k = kit();
    let before = k.fs.snapshot("f1");
    write(&k, "s1", "c1", "Design/notes.md", "x");
    let c = cx("s1", "chat", "c2", None);
    let mv = args([("from", "Design/icons/a.svg"), ("to", "Design/b.svg")]);
    assert!(run(&k, "move_path", mv, &c).unwrap().1.error.is_none());
    let (access, done) = undo(&k, "s1", "c3", "").unwrap();
    assert_eq!(
        access.preview[0].value,
        "Move of Design/icons/a.svg to Design/b.svg"
    );
    assert_eq!(
        access.preview[2].value,
        "Design/b.svg removed (it did not exist)"
    );
    assert_eq!(undid(&done).as_deref(), Some("c2"));
    let (_, done) = undo(&k, "s1", "c4", "").unwrap();
    assert_eq!(undid(&done).as_deref(), Some("c1"));
    assert_eq!(k.fs.snapshot("f1"), before);
    assert_eq!(code_of(undo(&k, "s1", "c5", "")), code::NOTHING_TO_UNDO);
}

#[test]
fn a_later_change_by_another_session_refuses_at_access() {
    let k = kit();
    write(&k, "s1", "c1", "Design/notes.md", "mine");
    write(&k, "s2", "c1", "Design/notes.md", "theirs");
    let now = k.fs.snapshot("f1");
    let refused = undo(&k, "s1", "c2", "Design/notes.md").expect_err("refused");
    let e = refused.error.unwrap();
    assert_eq!(e.code, code::CHANGED_SINCE);
    assert!(e.message.contains("Design/notes.md"), "{}", e.message);
    assert_eq!(k.fs.snapshot("f1"), now, "nothing changed");
    // Once the later change is undone, this one can be.
    assert!(undo(&k, "s2", "c2", "").is_ok());
    let (_, done) = undo(&k, "s1", "c3", "").unwrap();
    assert_eq!(undid(&done).as_deref(), Some("c1"));
}

#[test]
fn a_change_made_with_nothing_kept_is_not_undoable() {
    let k = kit();
    k.fs.irreversible("f1");
    write(&k, "s1", "c1", "Design/notes.md", "x");
    let refused = undo(&k, "s1", "c2", "Design/notes.md").expect_err("refused");
    assert_eq!(refused.error.unwrap().code, code::NOT_UNDOABLE);
    assert_eq!(k.fs.get("f1", "notes.md").as_deref(), Some("x"));
}

#[test]
fn after_an_undo_or_a_forget_there_is_nothing_to_undo() {
    let k = kit();
    write(&k, "s1", "c1", "Design/notes.md", "x");
    assert!(undo(&k, "s1", "c2", "Design/notes.md").is_ok());
    assert_eq!(
        code_of(undo(&k, "s1", "c3", "Design/notes.md")),
        code::NOTHING_TO_UNDO
    );
    write(&k, "s1", "c4", "Design/notes.md", "y");
    poll(harness_toolkit::files::FileSystem::forget(
        k.fs.as_ref(),
        &[SessionId::from("s1")],
    ))
    .unwrap();
    assert_eq!(code_of(undo(&k, "s1", "c5", "")), code::NOTHING_TO_UNDO);
}

#[test]
fn another_sessions_or_apps_change_is_never_found() {
    let k = kit();
    k.fs.link("other", "f1", "Design", false);
    write(&k, "s2", "c1", "Design/notes.md", "theirs");
    let c = cx("s1", "other", "c1", None);
    let r = cx("s1", "other", "c0", None);
    run(&k, "read_file", args([("path", "Design/icons/a.svg")]), &r).unwrap();
    let w = args([("path", "Design/icons/a.svg"), ("text", "app")]);
    assert!(run(&k, "write_file", w, &c).unwrap().1.error.is_none());
    let now = k.fs.snapshot("f1");
    let refused = undo(&k, "s1", "c2", "").expect_err("refused");
    let e = refused.error.unwrap();
    assert_eq!(e.code, code::NOTHING_TO_UNDO);
    assert!(!e.message.contains("Design/"), "{}", e.message);
    assert_eq!(
        code_of(undo(&k, "s1", "c3", "Design/notes.md")),
        code::NOTHING_TO_UNDO
    );
    assert_eq!(k.fs.snapshot("f1"), now);
}

#[test]
fn a_folder_now_linked_for_reading_only_refuses() {
    let k = kit();
    write(&k, "s1", "c1", "Design/notes.md", "x");
    k.fs.unlink("chat", "f1");
    k.fs.link("chat", "f1", "Design", true);
    assert_eq!(code_of(undo(&k, "s1", "c2", "")), code::READ_ONLY);
    k.fs.unlink("chat", "f1");
    assert_eq!(code_of(undo(&k, "s1", "c3", "")), code::NOT_LINKED);
    assert_eq!(k.fs.get("f1", "notes.md").as_deref(), Some("x"));
}

#[test]
fn every_result_fits_the_smallest_cap_with_long_paths() {
    let k = kit();
    let cap = Some(1024);
    let long = "n".repeat(150);
    for i in 0..32 {
        let path = format!("Design/{long}{i:02}.md");
        let c = cx("s1", "chat", &format!("w{i}"), cap);
        let (_, done) = run(&k, "write_file", args([("path", &path), ("text", "x")]), &c).unwrap();
        assert!(done.error.is_none());
    }
    let fits = |done: &ToolDone| {
        let t = match &done.error {
            Some(e) => e.message.clone(),
            None => text(done),
        };
        assert!(t.len() <= 1024, "{} bytes", t.len());
        t
    };
    // Nothing at notes.md: the message names ten paths at most, whole.
    let c = cx("s1", "chat", "u1", cap);
    let refused = run(&k, "undo_change", args([("path", "Design/notes.md")]), &c).unwrap_err();
    let t = fits(&refused);
    assert_eq!(refused.error.as_ref().unwrap().code, code::NOTHING_TO_UNDO);
    assert!((1..=10).contains(&t.matches(&long).count()), "{t}");
    // A long move, then its undo.
    let from = format!("Design/{long}00.md");
    let to = format!("Design/{long}/{long}/{long}.md");
    let c = cx("s1", "chat", "m1", cap);
    let mv = args([("from", from.as_str()), ("to", to.as_str())]);
    assert!(fits(&run(&k, "move_path", mv, &c).unwrap().1).starts_with("Moved"));
    write(&k, "s2", "x1", &to, "later");
    let c = cx("s1", "chat", "u2", cap);
    let refused = run(&k, "undo_change", args([("path", "")]), &c).unwrap_err();
    assert_eq!(refused.error.as_ref().unwrap().code, code::CHANGED_SINCE);
    fits(&refused);
    assert!(undo(&k, "s2", "x2", "").is_ok());
    let c = cx("s1", "chat", "u3", cap);
    let (_, done) = run(&k, "undo_change", args([("path", "")]), &c).unwrap();
    assert!(fits(&done).starts_with("Undid the move of"));
    assert_eq!(undid(&done).as_deref(), Some("m1"));
}

/// Two undos picked before either runs: the second finds its change
/// already undone and says so, rather than reporting an undo it did not do.
#[test]
fn a_second_undo_of_the_same_change_says_it_is_already_undone() {
    let k = kit();
    write(&k, "s1", "c1", "Design/notes.md", "a\n");
    write(&k, "s1", "c2", "Design/notes.md", "b\n");
    let t = k
        .tools
        .iter()
        .find(|t| t.spec().name == "undo_change")
        .unwrap();
    let input = args([("path", "")]);
    let (c3, c4) = (cx("s1", "chat", "c3", None), cx("s1", "chat", "c4", None));
    poll(t.access(&input, &c3).unwrap()).unwrap();
    poll(t.access(&input, &c4).unwrap()).unwrap();
    let ToolOutput::Done(first) = poll(t.call(&input, &c3)) else {
        panic!()
    };
    assert!(first.error.is_none(), "{first:?}");
    let ToolOutput::Done(second) = poll(t.call(&input, &c4)) else {
        panic!()
    };
    assert_eq!(second.error.as_ref().unwrap().code, code::NOTHING_TO_UNDO);
    assert_eq!(undid(&second), None);
    assert_eq!(k.fs.get("f1", "notes.md").as_deref(), Some("a\n"));
}

/// A file named inside a folder that was moved finds the move.
#[test]
fn a_path_inside_a_moved_folder_finds_the_move() {
    let k = kit();
    let before = k.fs.snapshot("f1");
    let c = cx("s1", "chat", "c1", None);
    let mv = args([("from", "Design/icons"), ("to", "Design/art")]);
    let (_, done) = run(&k, "move_path", mv, &c).unwrap();
    assert!(done.error.is_none(), "{done:?}");
    let (_, done) = undo(&k, "s1", "c2", "Design/art/a.svg").unwrap();
    assert!(done.error.is_none(), "{done:?}");
    assert_eq!(k.fs.snapshot("f1"), before);
}

/// A file edited outside since the change: refused at access, without
/// asking, and the edit stays.
#[test]
fn a_change_edited_outside_since_is_refused_without_asking() {
    let k = kit();
    write(&k, "s1", "c1", "Design/notes.md", "mine\n");
    k.fs.put("f1", "notes.md", "theirs\n");
    assert_eq!(
        code_of(undo(&k, "s1", "c2", "Design/notes.md")),
        code::UNDO_CONFLICT
    );
    assert_eq!(k.fs.get("f1", "notes.md").as_deref(), Some("theirs\n"));
}
