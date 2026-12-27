// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Files kit checks against `docs/kits.md`: paths, escapes, read-only and
//! protected places, edits and writes, limits, and undo.

use harness_core::future::BoxFuture;
use harness_core::kits::files_errors as code;
use harness_core::*;
use harness_toolkit::files::{ChangeId, FileSystem, FilesKit, MemoryFs, READ_MAX};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::cell::Cell;
use std::sync::Arc;

fn poll<T>(mut f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("the memory store is ready at once"),
    }
}

struct Kit {
    fs: Arc<MemoryFs>,
    tools: Vec<Arc<dyn Tool>>,
    next: Cell<u32>,
}

/// Design is writable, Notes is read only.
fn kit() -> Kit {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.link("chat", "f2", "Notes", true);
    fs.put("f1", "notes.md", "one\ntwo\nthree\n");
    fs.put("f1", ".git/config", "[core]");
    fs.put("f1", "sub/AGENTS.md", "rules");
    fs.put("f2", "todo.md", "milk\n");
    Kit {
        tools: FilesKit::new(fs.clone()).tools(),
        fs,
        next: Cell::new(0),
    }
}

fn ctx(app: &str, call: &str, cap: Option<usize>) -> ToolCtx {
    ToolCtx {
        session: SessionId::from("s1"),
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

fn s(v: &str) -> Value {
    Value::from(v)
}

fn args<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::object(pairs)
}

fn body(d: &ToolDone) -> String {
    d.content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.clone(),
            _ => String::new(),
        })
        .collect()
}

impl Kit {
    fn tool(&self, name: &str) -> &Arc<dyn Tool> {
        self.tools.iter().find(|t| t.spec().name == name).unwrap()
    }

    /// The call id the next `go` uses.
    fn next_call(&self) -> String {
        format!("c{}", self.next.get() + 1)
    }

    /// Resolve, then run, as the host does once policy allows the call.
    fn go_cap(&self, name: &str, input: Value, cap: Option<usize>) -> Result<String, String> {
        self.next.set(self.next.get() + 1);
        let c = ctx("chat", &format!("c{}", self.next.get()), cap);
        let t = self.tool(name);
        if let Err(e) = poll(t.access(&input, &c).unwrap()) {
            return Err(e.error.unwrap().code);
        }
        match poll(t.call(&input, &c)) {
            ToolOutput::Done(d) if d.error.is_none() => Ok(body(&d)),
            ToolOutput::Done(d) => Err(d.error.unwrap().code),
            ToolOutput::Ask(_) => panic!("files tools never ask"),
        }
    }

    fn go(&self, name: &str, input: Value) -> Result<String, String> {
        self.go_cap(name, input, None)
    }

    fn read(&self, path: &str) -> Result<String, String> {
        self.go("read_file", args([("path", s(path))]))
    }

    fn write(&self, path: &str, text: &str) -> Result<String, String> {
        self.go("write_file", args([("path", s(path)), ("text", s(text))]))
    }

    fn edit(&self, path: &str, find: &str, replace: &str) -> Result<String, String> {
        let input = args([
            ("path", s(path)),
            ("find", s(find)),
            ("replace", s(replace)),
        ]);
        self.go("edit_file", input)
    }
}

fn err(r: Result<String, String>) -> String {
    r.expect_err("the call fails")
}

#[test]
fn paths_that_step_out_or_start_elsewhere_are_refused() {
    let k = kit();
    for p in [
        "Design/sub/../notes.md",
        "Design/..",
        "Design\\..\\Notes\\todo.md",
        "Design/./../Notes/todo.md",
    ] {
        assert_eq!(err(k.read(p)), code::OUTSIDE_FOLDER, "{p}");
    }
    for p in [
        "",
        "   ",
        "/",
        "/Design/notes.md",
        "//Design/notes.md",
        "\\Design\\notes.md",
        "~",
        "~/Design/notes.md",
        "C:/Design/notes.md",
        "c:Design",
        "Other/notes.md",
        "Design2/notes.md",
    ] {
        assert_eq!(err(k.read(p)), code::NOT_LINKED, "{p:?}");
    }
}

#[test]
fn names_that_only_look_like_parent_steps_stay_inside() {
    let k = kit();
    k.fs.put("f1", "...", "dots");
    k.fs.put("f1", ".. x/a.md", "a");
    assert_eq!(k.read("Design/...").unwrap().lines().nth(1), Some("dots"));
    assert!(k.read("Design/.. x/a.md").is_ok());
    // A write to such a name lands inside the folder, under that name.
    k.write("Design/..../b.md", "b").unwrap();
    assert_eq!(k.fs.get("f1", "..../b.md").as_deref(), Some("b"));
}

#[test]
fn control_characters_are_refused_before_the_service() {
    let k = kit();
    for p in [
        "Design/a\u{0}.md",
        "Design/a\r.md",
        "Design/a\t.md",
        "Design/a\u{7f}.md",
        "Design/a\u{1b}[2J.md",
    ] {
        assert_eq!(err(k.write(p, "x")), code::NOT_FOUND, "{p:?}");
    }
    let names: Vec<String> = k.fs.snapshot("f1").into_iter().map(|(p, _)| p).collect();
    assert!(names.iter().all(|n| !n.starts_with('a')), "{names:?}");
}

#[test]
fn forgiving_spellings_name_the_same_place() {
    let k = kit();
    for p in [
        "Design/notes.md",
        " Design/notes.md ",
        "design/notes.md",
        "DESIGN/notes.md",
        "Design//notes.md",
        "Design/./notes.md",
        "Design\\notes.md",
        "Design/notes.md/",
    ] {
        let r = k.read(p).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        assert!(
            r.starts_with("Design/notes.md, lines 1 to 3 of 3."),
            "{p:?}"
        );
    }
    // The file name itself is not matched without case by the resolver.
    assert_eq!(err(k.read("Design/NOTES.md")), code::NOT_FOUND);
}

#[test]
fn protected_names_are_never_changed_however_they_are_spelled() {
    let k = kit();
    k.fs.put("f1", "x.md", "x");
    for p in [
        "Design/AGENTS.md",
        "Design/agents.md",
        "Design/sub/AGENTS.md",
        "Design/deep/er/AGENTS.override.md",
        "Design/AGENTS.md/",
        " Design/AGENTS.md ",
        "Design\\AGENTS.md",
        "Design/.git/config",
        "Design/.GIT/hooks/pre-commit",
        "Design/sub/.Hg/x",
        "Design",
        "Design/",
        "Design/.",
    ] {
        assert_eq!(err(k.write(p, "x")), code::PROTECTED, "write {p:?}");
        assert_eq!(err(k.edit(p, "a", "b")), code::PROTECTED, "edit {p:?}");
        let trash = k.go("trash_path", args([("path", s(p))]));
        assert_eq!(err(trash), code::PROTECTED, "trash {p:?}");
        let mv = args([("from", s("Design/x.md")), ("to", s(p))]);
        assert_eq!(err(k.go("move_path", mv)), code::PROTECTED, "move to {p:?}");
    }
    // A folder that holds a protected place is neither moved nor trashed.
    let mv = args([("from", s("Design/sub")), ("to", s("Design/other"))]);
    assert_eq!(err(k.go("move_path", mv)), code::PROTECTED);
    let trash = args([("path", s("Design/sub"))]);
    assert_eq!(err(k.go("trash_path", trash)), code::PROTECTED);
    assert_eq!(k.fs.get("f1", "sub/AGENTS.md").as_deref(), Some("rules"));
    assert_eq!(k.fs.get("f1", ".git/config").as_deref(), Some("[core]"));
    // The instruction file can be read; version-control metadata cannot.
    assert!(k.read("Design/sub/AGENTS.md").is_ok());
    for p in ["Design/.git/config", "Design/.Git/config"] {
        assert_eq!(err(k.read(p)), code::PROTECTED, "{p}");
    }
    let list = args([("path", s("Design/.git"))]);
    assert_eq!(err(k.go("list_dir", list)), code::PROTECTED);
    let search = args([("path", s("Design/.git")), ("query", s("core"))]);
    assert_eq!(err(k.go("search_files", search)), code::PROTECTED);
}

#[test]
fn a_read_only_folder_takes_no_change_by_any_spelling() {
    let k = kit();
    for p in [
        "Notes/todo.md",
        "notes/todo.md",
        " NOTES\\todo.md",
        "Notes/new.md",
    ] {
        assert_eq!(err(k.write(p, "x")), code::READ_ONLY, "{p}");
        assert_eq!(err(k.edit(p, "milk", "tea")), code::READ_ONLY, "{p}");
        let t = k.go("trash_path", args([("path", s(p))]));
        assert_eq!(err(t), code::READ_ONLY, "{p}");
    }
    let mv = args([("from", s("Notes/todo.md")), ("to", s("Notes/t.md"))]);
    assert_eq!(err(k.go("move_path", mv)), code::READ_ONLY);
    // Out of or into it, a move crosses folders.
    let out = args([("from", s("Notes/todo.md")), ("to", s("Design/t.md"))]);
    assert_eq!(err(k.go("move_path", out)), code::CROSS_FOLDER);
    let into = args([("from", s("Design/notes.md")), ("to", s("Notes/n.md"))]);
    assert_eq!(err(k.go("move_path", into)), code::CROSS_FOLDER);
    assert_eq!(k.fs.get("f2", "todo.md").as_deref(), Some("milk\n"));
    assert!(k.read("Notes/todo.md").is_ok());
}

#[test]
fn links_on_disk_never_lead_out_or_to_a_protected_place() {
    let k = kit();
    k.fs.symlink("f1", "out", None);
    k.fs.symlink("f1", "to-notes", Some(("f2", "")));
    k.fs.symlink("f1", "vcs", Some(("f1", ".git")));
    k.fs.symlink("f1", "rules", Some(("f1", "sub/AGENTS.md")));
    k.fs.symlink("f1", "loop-a", Some(("f1", "loop-b")));
    k.fs.symlink("f1", "loop-b", Some(("f1", "loop-a")));
    for p in ["Design/out", "Design/out/x", "Design/to-notes/todo.md"] {
        assert_eq!(err(k.read(p)), code::OUTSIDE_FOLDER, "{p}");
        assert_eq!(err(k.write(p, "x")), code::OUTSIDE_FOLDER, "{p}");
    }
    let list = args([("path", s("Design/to-notes"))]);
    assert_eq!(err(k.go("list_dir", list)), code::OUTSIDE_FOLDER);
    assert_eq!(err(k.read("Design/vcs/config")), code::PROTECTED);
    // A replace needs a full read first; the service then refuses it.
    k.read("Design/rules").unwrap();
    assert_eq!(err(k.write("Design/rules", "x")), code::PROTECTED);
    assert_eq!(err(k.read("Design/loop-a")), code::OUTSIDE_FOLDER);
    assert_eq!(k.fs.get("f2", "todo.md").as_deref(), Some("milk\n"));
    assert_eq!(k.fs.get("f1", "sub/AGENTS.md").as_deref(), Some("rules"));
}

#[test]
fn places_resolved_for_one_app_do_not_run_for_another() {
    let k = kit();
    k.fs.link("other", "f9", "Design", false);
    let t = k.tool("write_file");
    let input = args([("path", s("Design/a.md")), ("text", s("x"))]);
    let mine = ctx("chat", "c1", None);
    poll(t.access(&input, &mine).unwrap()).unwrap();
    let theirs = ctx("other", "c1", None);
    let ToolOutput::Done(d) = poll(t.call(&input, &theirs)) else {
        panic!("done");
    };
    assert_eq!(d.error.unwrap().code, "tool.unresolved");
    assert_eq!(k.fs.get("f1", "a.md"), None);
    assert_eq!(k.fs.get("f9", "a.md"), None);
    // The places are used once: a second run of the same call is refused.
    poll(t.access(&input, &mine).unwrap()).unwrap();
    assert!(matches!(poll(t.call(&input, &mine)), ToolOutput::Done(d) if d.error.is_none()));
    let ToolOutput::Done(d) = poll(t.call(&input, &mine)) else {
        panic!("done");
    };
    assert_eq!(d.error.unwrap().code, "tool.unresolved");
}

#[test]
fn an_edit_on_crlf_text_keeps_crlf_line_endings_at_the_line_steps() {
    let k = kit();
    k.fs.put("f1", "w.txt", "one\r\n  two  \r\nthree\r\n");
    k.edit("Design/w.txt", "two\nthree", "2\n3\n4").unwrap();
    assert_eq!(
        k.fs.get("f1", "w.txt").as_deref(),
        // The replacement takes the matched lines' indentation.
        Some("one\r\n  2\r\n  3\r\n  4\r\n")
    );
    // Lone carriage returns too.
    k.fs.put("f1", "m.txt", "a\r b \rc");
    k.edit("Design/m.txt", "b\nc", "B\nC").unwrap();
    assert_eq!(k.fs.get("f1", "m.txt").as_deref(), Some("a\r B\r C"));
}

#[test]
fn an_exact_edit_on_crlf_text_keeps_crlf_line_endings() {
    let k = kit();
    k.fs.put("f1", "w.txt", "one\r\ntwo\r\nthree\r\n");
    // A one-line find is matched exactly; the replacement has two lines.
    k.edit("Design/w.txt", "two", "2\n2b").unwrap();
    assert_eq!(
        k.fs.get("f1", "w.txt").as_deref(),
        Some("one\r\n2\r\n2b\r\nthree\r\n")
    );
}

#[test]
fn a_byte_order_mark_is_kept_by_an_exact_edit() {
    let k = kit();
    k.fs.put("f1", "b.md", "\u{feff}title\nbody\n");
    k.edit("Design/b.md", "body", "text").unwrap();
    assert_eq!(
        k.fs.get("f1", "b.md").as_deref(),
        Some("\u{feff}title\ntext\n")
    );
}

#[test]
fn the_line_steps_see_past_a_byte_order_mark() {
    let k = kit();
    k.fs.put("f1", "b.md", "\u{feff}title  \nbody\n");
    // No exact match (the file has trailing spaces); the trailing-space
    // step should find the two lines.
    k.edit("Design/b.md", "title\nbody", "T\nB").unwrap();
    assert_eq!(k.fs.get("f1", "b.md").as_deref(), Some("\u{feff}T\nB\n"));
}

#[test]
fn empty_files_and_empty_text() {
    let k = kit();
    k.write("Design/e.md", "").unwrap();
    assert_eq!(k.fs.get("f1", "e.md").as_deref(), Some(""));
    assert_eq!(k.read("Design/e.md").unwrap(), "Design/e.md is empty.\n");
    assert_eq!(err(k.edit("Design/e.md", "x", "y")), code::NO_MATCH);
    assert_eq!(err(k.edit("Design/notes.md", "", "y")), "tool.input");
    let add = args([
        ("path", s("Design/e.md")),
        ("text", s("tail")),
        ("append", Value::Bool(true)),
    ]);
    assert!(k
        .go("write_file", add)
        .unwrap()
        .starts_with("Appended 4 bytes"));
    assert_eq!(k.fs.get("f1", "e.md").as_deref(), Some("tail"));
    // A write over a folder is refused and the folder stays.
    assert_eq!(err(k.write("Design/sub", "x")), code::IS_FOLDER);
    assert_eq!(k.fs.get("f1", "sub/AGENTS.md").as_deref(), Some("rules"));
    // A file used as a folder.
    assert_eq!(err(k.write("Design/notes.md/x", "x")), code::NOT_FOUND);
}

#[test]
fn exact_matching_comes_first_and_ambiguity_names_the_lines() {
    let k = kit();
    // Exact once, though the trimmed lines would match twice.
    k.fs.put("f1", "a.md", "  x\nx\n");
    let r = k.edit("Design/a.md", "x\n", "y\n");
    let Err(c) = r else {
        panic!("x\\n occurs twice exactly: {r:?}");
    };
    assert_eq!(c, code::MANY_MATCHES);
    k.fs.put("f1", "b.md", "  x \nx\n");
    let r = k.edit("Design/b.md", "  x ", "y").unwrap();
    assert!(r.contains("the exact text"), "{r}");
    assert_eq!(k.fs.get("f1", "b.md").as_deref(), Some("y\nx\n"));
    // A find written with CRLF still finds LF lines, which stay LF.
    k.edit("Design/notes.md", "one\r\ntwo", "1\n2").unwrap();
    assert_eq!(k.fs.get("f1", "notes.md").as_deref(), Some("1\n2\nthree\n"));
    // Many matches list their display lines, and nothing is written.
    k.fs.put("f1", "m.md", "a\nb\na\nb\na\n");
    let input = args([
        ("path", s("Design/m.md")),
        ("find", s("a")),
        ("replace", s("z")),
    ]);
    let t = k.tool("edit_file");
    let c = ctx("chat", "m1", None);
    poll(t.access(&input, &c).unwrap()).unwrap();
    let ToolOutput::Done(d) = poll(t.call(&input, &c)) else {
        panic!("done");
    };
    assert!(
        body(&d).contains("3 places, on lines 1, 3, 5"),
        "{}",
        body(&d)
    );
    assert_eq!(k.fs.get("f1", "m.md").as_deref(), Some("a\nb\na\nb\na\n"));
}

#[test]
fn text_with_a_nul_is_not_read_edited_or_searched() {
    let k = kit();
    k.fs.put("f1", "bin.dat", "abc\0def needle\n");
    assert_eq!(err(k.read("Design/bin.dat")), code::NOT_TEXT);
    assert_eq!(err(k.edit("Design/bin.dat", "abc", "x")), code::NOT_TEXT);
    let q = args([
        ("path", s("Design")),
        ("query", s("needle")),
        ("in", s("text")),
    ]);
    assert!(k
        .go("search_files", q)
        .unwrap()
        .starts_with("Nothing under"));
}

#[test]
fn large_files_page_and_files_over_the_limit_are_refused() {
    let k = kit();
    let big: String = (0..60_000).map(|n| format!("line {n:06}\n")).collect();
    assert!(big.len() > 600_000);
    k.fs.put("f1", "big.txt", &big);
    let page = |from: u64| {
        let input = args([
            ("path", s("Design/big.txt")),
            ("from_line", Value::from(from)),
        ]);
        k.go_cap("read_file", input, Some(1024)).unwrap()
    };
    let first = page(1);
    assert!(first.len() <= 1024);
    assert!(first.starts_with("Design/big.txt, lines 1 to "), "{first}");
    let last = page(60_000);
    assert!(last.contains("line 059999\n"), "{last}");
    assert!(page(60_001).contains("past the end"));
    let huge = "a\n".repeat(READ_MAX / 2 + 1);
    k.fs.put("f1", "huge.txt", &huge);
    // Over the whole-read limit a file is read by window; it is still
    // too large to change.
    let window = k.read("Design/huge.txt").unwrap();
    assert!(
        window.starts_with("Design/huge.txt, lines 1 to "),
        "{window}"
    );
    assert_eq!(err(k.edit("Design/huge.txt", "a", "b")), code::TOO_LARGE);
}

#[test]
fn a_listing_pages_through_every_name_once_at_the_smallest_cap() {
    let k = kit();
    let mut want = Vec::new();
    for n in 0..120 {
        let name = format!("file-{n:03}-{}.md", "é".repeat(n % 7));
        k.fs.put("f1", &format!("many/{name}"), "x");
        want.push(name);
    }
    want.sort();
    let mut got: Vec<String> = Vec::new();
    let mut after = String::new();
    for _ in 0..200 {
        let input = args([("path", s("Design/many")), ("after", s(&after))]);
        let page = k.go_cap("list_dir", input, Some(100)).unwrap();
        assert!(page.len() <= 1024, "{}", page.len());
        let mut next = None;
        for line in page.lines().skip(1) {
            if let Some(rest) = line.split(" Call again with after = ").nth(1) {
                next = Some(rest.trim_end_matches(" to go on.").to_owned());
            } else if let Some((name, _)) = line.split_once("  ") {
                got.push(name.to_owned());
            }
        }
        match next {
            Some(n) => after = n,
            None => break,
        }
    }
    assert_eq!(got, want);
}

#[test]
fn search_fits_the_cap_and_counts_what_it_leaves_out() {
    let k = kit();
    for n in 0..300 {
        k.fs.put(
            "f1",
            &format!("s/{n:03}.md"),
            "needle here\nand needle again\n",
        );
    }
    let q = args([
        ("path", s("Design/s")),
        ("query", s("NEEDLE")),
        ("in", s("text")),
    ]);
    let r = k.go_cap("search_files", q, Some(1024)).unwrap();
    assert!(r.len() <= 1024, "{}", r.len());
    let shown = r.lines().filter(|l| l.starts_with("Design/s/")).count();
    let last = r.lines().last().unwrap();
    let left: usize = last.split(' ').next().unwrap().parse().unwrap();
    // A content search asks the service for 250 lines at most.
    assert_eq!(shown + left, 250, "{last}");
}

#[test]
fn every_change_is_undone_by_its_call_only_for_its_app() {
    let k = kit();
    let by = |call: String| ChangeId {
        session: SessionId::from("s1"),
        call: CallId::from(call.as_str()),
    };
    let before = k.fs.snapshot("f1");
    k.read("Design/notes.md").unwrap();
    let w = by(k.next_call());
    k.write("Design/notes.md", "gone").unwrap();
    let e = by(k.next_call());
    k.edit("Design/notes.md", "gone", "edited").unwrap();
    let m = by(k.next_call());
    let mv = args([
        ("from", s("Design/notes.md")),
        ("to", s("Design/new/dir/n.md")),
    ]);
    k.go("move_path", mv).unwrap();
    let t = by(k.next_call());
    k.go("trash_path", args([("path", s("Design/new"))]))
        .unwrap();
    assert_eq!(k.fs.trashed(), ["f1/new"]);
    // Another app's undo changes nothing.
    poll(k.fs.undo(&AppId::from("other"), &t)).unwrap();
    assert_eq!(k.fs.get("f1", "new/dir/n.md"), None);
    let app = AppId::from("chat");
    for change in [&t, &m, &e, &w] {
        poll(k.fs.undo(&app, change)).unwrap();
    }
    assert_eq!(k.fs.snapshot("f1"), before);
    assert!(k.fs.trashed().is_empty());
    // Undoing again, or after the session is forgotten, changes nothing.
    poll(k.fs.undo(&app, &w)).unwrap();
    assert_eq!(k.fs.snapshot("f1"), before);
    k.read("Design/notes.md").unwrap();
    let w2 = by(k.next_call());
    k.write("Design/notes.md", "later").unwrap();
    poll(k.fs.forget(&[SessionId::from("s1")])).unwrap();
    poll(k.fs.undo(&app, &w2)).unwrap();
    assert_eq!(k.fs.get("f1", "notes.md").as_deref(), Some("later"));
}
