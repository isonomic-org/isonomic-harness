// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser kit: the surface contract over the scripted fake, the
//! four page tools over it, and a golden file of what the model reads.
//! `UPDATE_SNAPSHOTS=1 cargo test -p harness-toolkit --test browser`
//! rewrites the golden file.

use harness_core::access::Access;
use harness_core::kits::browser_errors as code;
use harness_core::*;
use harness_toolkit::browser::contract::{self, pages, ELSEWHERE, HOME, RESULTS};
use harness_toolkit::browser::{browser_kit, Doc, ScriptedSurface, Surface};
use harness_toolkit::files::contract::wait;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

#[test]
fn the_scripted_surface_passes_the_contract() {
    let ran = contract::run(ScriptedSurface::new);
    ran.assert_complete(contract::SURFACE_ROWS, &[]);
    assert_eq!(ran.rows.len(), contract::SURFACE_ROWS.len());
}

struct Kit {
    surface: Arc<ScriptedSurface>,
    tools: Vec<Arc<dyn Tool>>,
    calls: std::cell::Cell<u32>,
}

fn kit() -> Kit {
    let surface = Arc::new(ScriptedSurface::new());
    for (url, doc) in pages() {
        surface.serve(url, doc);
    }
    let tools = browser_kit(surface.clone());
    Kit {
        surface,
        tools,
        calls: 0.into(),
    }
}

fn cx_in(session: &str, call: &str, cap: Option<usize>) -> ToolCtx {
    ToolCtx {
        session: SessionId::from(session),
        app: AppId::from("chat"),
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

impl Kit {
    fn tool(&self, name: &str) -> &Arc<dyn Tool> {
        self.tools.iter().find(|t| t.spec().name == name).unwrap()
    }

    /// Resolve, then run: what the host does with an allowed call.
    fn run_as(&self, name: &str, input: &Value, cx: &ToolCtx) -> (Option<Access>, ToolDone) {
        let t = self.tool(name);
        match wait(t.access(input, cx).expect("a kit tool resolves")) {
            Err(done) => (None, done),
            Ok(access) => match wait(t.call(input, cx)) {
                ToolOutput::Done(d) => (Some(access), d),
                ToolOutput::Ask(_) => panic!("page tools never ask"),
            },
        }
    }

    fn run(&self, name: &str, input: Value) -> (Option<Access>, ToolDone) {
        self.calls.set(self.calls.get() + 1);
        let cx = cx_in("s1", &format!("c{}", self.calls.get()), None);
        self.run_as(name, &input, &cx)
    }

    fn ok(&self, name: &str, input: Value) -> String {
        let (_, done) = self.run(name, input);
        assert_eq!(done.error, None, "{name}");
        text(&done).to_owned()
    }
}

fn text(d: &ToolDone) -> &str {
    match d.content.first() {
        Some(Block::Text { text }) => text,
        other => panic!("one text block, not {other:?}"),
    }
}

fn code_of(d: &ToolDone) -> Option<&str> {
    d.error.as_ref().map(|e| e.code.as_str())
}

/// The ref on the line that names `name`.
fn ref_in(out: &str, name: &str) -> String {
    let line = out
        .lines()
        .find(|l| l.contains(name))
        .expect("the element is shown");
    let from = line.find("[ref=").expect("a ref") + 5;
    line[from..].split(']').next().unwrap().to_owned()
}

#[test]
fn the_tools_are_the_browser_kit() {
    let k = kit();
    let names: Vec<String> = k.tools.iter().map(|t| t.spec().name).collect();
    assert_eq!(names, ["page_open", "page_read", "page_act", "page_close"]);
    for t in &k.tools {
        assert_eq!(t.kit().map(|m| m.kit), Some("browser"));
    }
}

#[test]
fn open_read_act_close() {
    let k = kit();
    let (access, done) = k.run("page_open", args([("url", HOME)]));
    let access = access.expect("resolved");
    assert_eq!(
        (access.scope.kind.clone(), access.scope.id.as_str()),
        (ScopeKind::Web, "pages")
    );
    assert_eq!(access.preview[0].value, HOME);
    assert_eq!(access.remember, Remember::Once);
    let opened = text(&done).to_owned();
    assert!(opened
        .starts_with("Page p1: Shop\nhttps://shop.example.org/\n- heading \"Shop\" [level=1]\n"));
    assert!(opened.ends_with("Open pages: p1 Shop (example.org).\n"));
    let meta = done.meta.expect("meta");
    assert_eq!(meta.get("page").and_then(Value::as_str), Some("p1"));
    assert_eq!(meta.get("scope").and_then(Value::as_str), Some("pages"));
    assert_eq!(meta.get("backend").and_then(Value::as_str), Some("host"));

    // Reading gives the same page; find narrows it.
    assert_eq!(k.ok("page_read", args([("page", "p1")])), opened);
    let found = k.ok("page_read", args([("page", "p1"), ("find", "SEARCH")]));
    assert_eq!(
        found,
        "Page p1: Shop\nhttps://shop.example.org/\n- textbox \"Search\" = \"\" [ref=e2]\nOpen pages: p1 Shop (example.org).\n"
    );
    let nothing = k.ok("page_read", args([("page", "p1"), ("find", "zebra")]));
    assert!(nothing.contains("Nothing on the page contains \"zebra\".\n"));

    // An action resolves to the site, the element and the text, whole.
    let field = ref_in(&opened, "Search");
    let typing = args([
        ("page", "p1"),
        ("ref", &field),
        ("action", "type"),
        ("text", "green tea"),
    ]);
    let (access, done) = k.run("page_act", typing);
    let access = access.expect("resolved");
    assert_eq!(access.scope.kind, ScopeKind::Site);
    assert_eq!(
        (access.scope.id.as_str(), access.scope.label.as_str()),
        ("example.org", "example.org")
    );
    let shown: Vec<(&str, &str)> = access
        .preview
        .iter()
        .map(|p| (p.label.as_str(), p.value.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Site", "example.org"),
            ("Action", "type"),
            ("On", "textbox \"Search\""),
            ("Text", "green tea")
        ]
    );
    assert!(!access.reversible);
    assert_eq!(access.remember, Remember::Session);
    let typed = text(&done);
    // The report holds what is new on the page, under its context.
    assert!(
        typed.starts_with("The page changed.\nPage p1: Shop\n"),
        "{typed}"
    );
    assert!(typed.contains("+ - textbox \"Search\" = \"green tea\" [ref=e2]\n"));
    assert_eq!(
        done.meta
            .as_ref()
            .and_then(|m| m.get("scope"))
            .and_then(Value::as_str),
        Some("example.org")
    );

    // Submitting moves the page; the result says so and shows it fresh.
    let moved = k.ok(
        "page_act",
        args([("page", "p1"), ("ref", &field), ("action", "submit")]),
    );
    assert!(moved.starts_with(&format!("Went to {RESULTS}.\nPage p1: Results\n")));
    // The old ref is stale now, with a sentence that says what to do.
    let (access, done) = k.run(
        "page_act",
        args([("page", "p1"), ("ref", &field), ("action", "click")]),
    );
    assert!(access.is_none());
    assert_eq!(code_of(&done), Some(code::STALE_REF));
    assert!(text(&done).contains("page_read"));

    // Back and scroll need no ref.
    let back = k.ok("page_act", args([("page", "p1"), ("action", "back")]));
    assert!(back.starts_with(&format!("Went to {HOME}.\n")));
    let scrolled = k.ok(
        "page_act",
        args([("page", "p1"), ("action", "scroll"), ("text", "down")]),
    );
    assert!(scrolled.starts_with("Nothing changed.\nPage p1: Shop\n"));

    // Another site is another scope.
    let link = ref_in(&back, "Checkout");
    let (access, done) = k.run(
        "page_act",
        args([("page", "p1"), ("ref", &link), ("action", "click")]),
    );
    assert_eq!(access.expect("resolved").scope.id, "example.org");
    assert!(text(&done).starts_with(&format!("Went to {ELSEWHERE}.")));
    let pay = ref_in(text(&done), "Pay now");
    let (access, _) = k.run(
        "page_act",
        args([("page", "p1"), ("ref", &pay), ("action", "click")]),
    );
    assert_eq!(access.expect("resolved").scope.id, "example.net");

    let closed = k.ok("page_close", args([("page", "p1")]));
    assert_eq!(closed, "Closed p1.\nOpen pages: none.\n");
    let (_, done) = k.run("page_read", args([("page", "p1")]));
    assert_eq!(code_of(&done), Some(code::UNKNOWN_PAGE));
}

#[test]
fn typing_into_a_secret_field_is_refused_before_anyone_is_asked() {
    let k = kit();
    let opened = k.ok("page_open", args([("url", HOME)]));
    let secret = ref_in(&opened, "Password");
    let input = args([
        ("page", "p1"),
        ("ref", &secret),
        ("action", "type"),
        ("text", "hunter2"),
    ]);
    let (access, done) = k.run("page_act", input);
    assert!(
        access.is_none(),
        "a refusal is the result, never an approval"
    );
    assert_eq!(code_of(&done), Some(code::SECRET_FIELD));
    assert!(!text(&done).contains("hunter2"));
    assert!(!k
        .ok("page_read", args([("page", "p1")]))
        .contains("hunter2"));
}

#[test]
fn a_fourth_page_is_refused_and_reuse_is_not_a_fourth() {
    let k = kit();
    for _ in 0..3 {
        k.ok("page_open", args([("url", HOME)]));
    }
    let (access, done) = k.run("page_open", args([("url", RESULTS)]));
    assert!(
        access.is_some(),
        "the address is fine; the service refuses the page"
    );
    assert_eq!(code_of(&done), Some(code::TOO_MANY));
    assert_eq!(
        text(&done),
        "Three pages are open: p1, p2, p3. Close one or reuse one with page."
    );
    let reused = k.ok("page_open", args([("url", RESULTS), ("page", "p2")]));
    assert!(reused.starts_with("Page p2: Results\n"));
    assert!(reused.ends_with(
        "Open pages: p1 Shop (example.org); p2 Results (example.org); p3 Shop (example.org).\n"
    ));
    k.ok("page_close", args([("page", "p1")]));
    assert!(k
        .ok("page_open", args([("url", HOME)]))
        .starts_with("Page p4: Shop\n"));
}

#[test]
fn every_browser_error_and_bad_field_is_a_result() {
    let k = kit();
    let opened = k.ok("page_open", args([("url", HOME)]));
    let link = ref_in(&opened, "Checkout");
    let rows: Vec<(&str, Value, &str)> = vec![
        ("page_open", args([]), "tool.input"),
        ("page_open", args([("url", " ")]), "tool.input"),
        (
            "page_open",
            args([("url", "ftp://shop.example.org/")]),
            "tool.input",
        ),
        (
            "page_open",
            args([("url", "javascript:alert(1)")]),
            "tool.input",
        ),
        (
            "page_open",
            args([("url", "https://127.0.0.1/")]),
            code::BLOCKED_ADDRESS,
        ),
        (
            "page_open",
            args([("url", "https://[::ffff:10.0.0.1]/")]),
            code::BLOCKED_ADDRESS,
        ),
        (
            "page_open",
            args([("url", "https://localhost/")]),
            code::BLOCKED_ADDRESS,
        ),
        (
            "page_open",
            args([("url", "https://shop.example.org/none")]),
            code::FAILED,
        ),
        (
            "page_open",
            args([("url", HOME), ("page", "p9")]),
            code::UNKNOWN_PAGE,
        ),
        ("page_read", args([]), "tool.input"),
        ("page_read", args([("page", "p9")]), code::UNKNOWN_PAGE),
        (
            "page_read",
            Value::object([("page", Value::from("p1")), ("part", Value::from(0u64))]),
            "tool.input",
        ),
        (
            "page_read",
            Value::object([("page", Value::from("p1")), ("part", Value::from("x"))]),
            "tool.input",
        ),
        (
            "page_read",
            Value::object([("page", Value::from("p1")), ("part", Value::from(2u64))]),
            "tool.input",
        ),
        ("page_close", args([]), "tool.input"),
        ("page_close", args([("page", "p9")]), code::UNKNOWN_PAGE),
        (
            "page_act",
            args([("action", "click"), ("ref", &link)]),
            "tool.input",
        ),
        (
            "page_act",
            args([("page", "p1"), ("ref", &link)]),
            "tool.input",
        ),
        (
            "page_act",
            args([("page", "p1"), ("ref", &link), ("action", "evaluate")]),
            "tool.input",
        ),
        (
            "page_act",
            args([("page", "p1"), ("action", "click")]),
            "tool.input",
        ),
        (
            "page_act",
            args([("page", "p1"), ("ref", &link), ("action", "type")]),
            code::FAILED,
        ),
        (
            "page_act",
            args([("page", "p1"), ("ref", &link), ("action", "select")]),
            "tool.input",
        ),
        (
            "page_act",
            args([("page", "p1"), ("action", "scroll"), ("text", "left")]),
            "tool.input",
        ),
        (
            "page_act",
            args([("page", "p9"), ("ref", &link), ("action", "click")]),
            code::UNKNOWN_PAGE,
        ),
        (
            "page_act",
            args([("page", "p1"), ("ref", "e99"), ("action", "click")]),
            code::STALE_REF,
        ),
        (
            "page_act",
            args([("page", "p1"), ("ref", "nine"), ("action", "click")]),
            code::STALE_REF,
        ),
        (
            "page_act",
            args([
                ("page", "p1"),
                ("ref", &link),
                ("action", "type"),
                ("text", "x"),
            ]),
            code::FAILED,
        ),
        (
            "page_act",
            args([("page", "p1"), ("action", "accept")]),
            code::FAILED,
        ),
    ];
    for (name, input, want) in rows {
        let (_, done) = k.run(name, input.clone());
        assert_eq!(code_of(&done), Some(want), "{name} {input:?}");
        assert_eq!(done.outcome, ToolOutcome::Error);
    }
    // An option the list does not have.
    let sort = ref_in(&opened, "Sort by");
    let (_, done) = k.run(
        "page_act",
        args([
            ("page", "p1"),
            ("ref", &sort),
            ("action", "select"),
            ("text", "Colour"),
        ]),
    );
    assert_eq!(code_of(&done), Some(code::FAILED));
    assert_eq!(text(&done), "No option contains \"Colour\".");
    assert_eq!(k.surface.pages(&SessionId::from("s1")).len(), 1);
}

/// An action runs on what its access resolved: not without it, and not
/// when the page has changed since.
#[test]
fn an_action_runs_only_on_what_was_resolved() {
    let k = kit();
    let opened = k.ok("page_open", args([("url", HOME)]));
    let link = ref_in(&opened, "Checkout");
    let click = args([("page", "p1"), ("ref", &link), ("action", "click")]);
    let act = k.tool("page_act");
    let ToolOutput::Done(done) = wait(act.call(&click, &cx_in("s1", "x1", None))) else {
        panic!()
    };
    assert_eq!(code_of(&done), Some("tool.unresolved"));

    // Resolved, then the page moves before the run (as while the person
    // is asked): the action is stale, and nothing was clicked.
    let waiting = cx_in("s1", "x2", None);
    wait(act.access(&click, &waiting).unwrap()).expect("resolved");
    let go = ref_in(&opened, "Go");
    k.ok(
        "page_act",
        args([("page", "p1"), ("ref", &go), ("action", "click")]),
    );
    let ToolOutput::Done(done) = wait(act.call(&click, &waiting)) else {
        panic!()
    };
    assert_eq!(code_of(&done), Some(code::STALE_REF));
    assert!(k.ok("page_read", args([("page", "p1")])).contains(RESULTS));

    // Another session's call with the same id finds nothing kept.
    let mine = cx_in("s1", "x3", None);
    let back = args([("page", "p1"), ("action", "back")]);
    wait(act.access(&back, &mine).unwrap()).expect("resolved");
    let ToolOutput::Done(done) = wait(act.call(&back, &cx_in("s2", "x3", None))) else {
        panic!()
    };
    assert_eq!(code_of(&done), Some("tool.unresolved"));
}

/// Invariant 9 for a page: no result is over its cap, and the parts of a
/// long page cover its text with no gap and no overlap.
#[test]
fn a_long_page_is_read_in_parts_inside_the_cap() {
    let mut doc = Doc::new(&"A very long title ".repeat(20));
    for i in 0..300 {
        doc = doc
            .text(&format!("Paragraph {i} {}", "é".repeat(i % 40)))
            .link(&format!("Link {i}"), HOME);
    }
    for cap in [Some(1024), Some(2048), None] {
        let k = kit();
        k.surface.serve("https://long.example.org/", doc.clone());
        let limit = cap.unwrap_or(8 * 1024);
        let cx = |n: u32| cx_in("s1", &format!("c{n}"), cap);
        let open = args([("url", "https://long.example.org/")]);
        let (_, first) = k.run_as("page_open", &open, &cx(0));
        assert!(text(&first).len() <= limit);
        assert!(text(&first).contains("Go on with page_read, part = 2."));
        let whole = wait(k.surface.read(&SessionId::from("s1"), "p1"))
            .unwrap()
            .text;
        let mut seen = String::new();
        let mut part = 1u64;
        loop {
            let input = Value::object([("page", Value::from("p1")), ("part", Value::from(part))]);
            let (_, done) = k.run_as("page_read", &input, &cx(part as u32));
            let out = text(&done);
            assert!(out.len() <= limit, "{} over {limit}", out.len());
            let body_from = out.match_indices('\n').nth(2).unwrap().0 + 1;
            let body_to = out.rfind("Open pages:").unwrap();
            seen.push_str(&out[body_from..body_to]);
            if out.contains(", the last.\n") {
                break;
            }
            part += 1;
        }
        assert_eq!(seen, whole, "cap {cap:?}");
        if part == 1 {
            panic!("the page should not fit one part");
        }
    }
}

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/browser.txt");

/// What the model reads, call by call, over the contract's pages.
#[test]
fn the_page_text_matches_its_golden_file() {
    let k = kit();
    let mut now = String::new();
    let mut show = |name: &str, input: Value| {
        let (_, done) = k.run(name, input.clone());
        let shown = serde_json::to_string(&input).unwrap();
        now.push_str(&format!("== {name} {shown}\n{}", text(&done)));
        if !now.ends_with('\n') {
            now.push('\n');
        }
        text(&done).to_owned()
    };
    let home = show("page_open", args([("url", HOME)]));
    let (search, sort, link) = (
        ref_in(&home, "Search"),
        ref_in(&home, "Sort by"),
        ref_in(&home, "Checkout"),
    );
    let secret = ref_in(&home, "Password");
    show(
        "page_act",
        args([
            ("page", "p1"),
            ("ref", &search),
            ("action", "type"),
            ("text", "green tea"),
        ]),
    );
    show(
        "page_act",
        args([
            ("page", "p1"),
            ("ref", &sort),
            ("action", "select"),
            ("text", "Name"),
        ]),
    );
    show(
        "page_act",
        args([
            ("page", "p1"),
            ("ref", &secret),
            ("action", "type"),
            ("text", "hunter2"),
        ]),
    );
    show("page_read", args([("page", "p1"), ("find", "box")]));
    show(
        "page_act",
        args([("page", "p1"), ("ref", &search), ("action", "submit")]),
    );
    show(
        "page_act",
        args([("page", "p1"), ("ref", &search), ("action", "click")]),
    );
    show("page_open", args([("url", ELSEWHERE)]));
    show("page_act", args([("page", "p1"), ("action", "back")]));
    show(
        "page_act",
        args([("page", "p1"), ("ref", &link), ("action", "click")]),
    );
    show("page_open", args([("url", RESULTS)]));
    show("page_open", args([("url", HOME)]));
    show("page_open", args([("url", HOME), ("page", "p3")]));
    show("page_open", args([("url", "https://192.168.1.1/")]));
    show("page_close", args([("page", "p2")]));
    show("page_read", args([("page", "p2")]));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(GOLDEN, &now).unwrap();
    }
    let saved = std::fs::read_to_string(GOLDEN).unwrap_or_default();
    assert!(
        saved == now,
        "page text changed: rerun with UPDATE_SNAPSHOTS=1 and review the diff\n{now}"
    );
}
