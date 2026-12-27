// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checks of the browser kit against `docs/kits-browser.md`: page ids, actions
//! and purges, links and forms to private addresses, and a page shown in
//! parts.

use harness_core::kits::browser_errors as bcode;
use harness_core::*;
use harness_toolkit::browser::contract::{pages, HOME};
use harness_toolkit::browser::{BrowserKit, Doc, ScriptedSurface, Surface};
use harness_toolkit::files::contract::wait;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

fn cx(session: &str, call: &str, cap: Option<usize>) -> ToolCtx {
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

fn tool<'a>(tools: &'a [Arc<dyn Tool>], name: &str) -> &'a Arc<dyn Tool> {
    tools.iter().find(|t| t.spec().name == name).unwrap()
}

/// Resolve, then run, as the host does with an allowed call.
fn run(tools: &[Arc<dyn Tool>], name: &str, input: &Value, cx: &ToolCtx) -> ToolDone {
    let t = tool(tools, name);
    match wait(t.access(input, cx).expect("a kit tool resolves")) {
        Err(done) => done,
        Ok(_) => match wait(t.call(input, cx)) {
            ToolOutput::Done(d) => d,
            ToolOutput::Ask(_) => panic!("kit tools never ask"),
        },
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

fn url(u: &str) -> Value {
    Value::object([("url", Value::from(u))])
}

fn browser() -> (Arc<ScriptedSurface>, BrowserKit, Vec<Arc<dyn Tool>>) {
    let surface = Arc::new(ScriptedSurface::new());
    for (u, doc) in pages() {
        surface.serve(u, doc);
    }
    surface.serve(
        "https://lure.example.org/",
        Doc::new("Lure")
            .link("Inside", "https://169.254.169.254/latest/")
            .link("Mapped", "https://[::ffff:10.0.0.1]/")
            .button("Send", Some("https://0x7f000001/")),
    );
    let kit = BrowserKit::new(surface.clone());
    let tools = kit.tools();
    (surface, kit, tools)
}

fn act(page: &str, r: &str, action: &str) -> Value {
    Value::object([
        ("page", Value::from(page)),
        ("ref", Value::from(r)),
        ("action", Value::from(action)),
    ])
}

fn ref_in(out: &str, name: &str) -> String {
    let line = out.lines().find(|l| l.contains(name)).expect("shown");
    let from = line.find("[ref=").expect("a ref") + 5;
    line[from..].split(']').next().unwrap().to_owned()
}

#[test]
fn a_page_belongs_to_its_session_and_its_id_is_never_reused() {
    let (surface, _, tools) = browser();
    let open = run(&tools, "page_open", &url(HOME), &cx("s1", "o1", None));
    assert_eq!(code_of(&open), None);
    let go = ref_in(text(&open), "Go");
    let page = |p: &str| Value::object([("page", Value::from(p))]);
    // Another session can neither read, act on, reuse nor close it.
    let s2 = |c: &str| cx("s2", c, None);
    assert_eq!(
        code_of(&run(&tools, "page_read", &page("p1"), &s2("r"))),
        Some(bcode::UNKNOWN_PAGE)
    );
    assert_eq!(
        code_of(&run(&tools, "page_act", &act("p1", &go, "click"), &s2("a"))),
        Some(bcode::UNKNOWN_PAGE)
    );
    let reuse = Value::object([("url", Value::from(HOME)), ("page", Value::from("p1"))]);
    assert_eq!(
        code_of(&run(&tools, "page_open", &reuse, &s2("o"))),
        Some(bcode::UNKNOWN_PAGE)
    );
    assert_eq!(
        code_of(&run(&tools, "page_close", &page("p1"), &s2("c"))),
        Some(bcode::UNKNOWN_PAGE)
    );
    assert_eq!(surface.pages(&SessionId::from("s1")).len(), 1);
    assert!(surface.pages(&SessionId::from("s2")).is_empty());

    // A target resolved in one session does not run in another under
    // the same call id.
    let t = tool(&tools, "page_act");
    let mine = cx("s1", "shared", None);
    wait(t.access(&act("p1", &go, "click"), &mine).unwrap()).expect("resolved");
    let ToolOutput::Done(done) = wait(t.call(&act("p1", &go, "click"), &cx("s2", "shared", None)))
    else {
        panic!()
    };
    assert_eq!(code_of(&done), Some("tool.unresolved"));

    // Closed and opened again: a new id.
    run(&tools, "page_close", &page("p1"), &cx("s1", "c1", None));
    let again = run(&tools, "page_open", &url(HOME), &cx("s1", "o2", None));
    assert!(text(&again).starts_with("Page p2:"), "{}", text(&again));
}

#[test]
fn every_action_is_scoped_to_the_site_and_offered_for_the_session_at_most() {
    let (_, _, tools) = browser();
    let opened = run(&tools, "page_open", &url(HOME), &cx("s1", "o", None));
    let out = text(&opened).to_owned();
    let t = tool(&tools, "page_act");
    let mut cases = vec![
        act("p1", &ref_in(&out, "Checkout"), "click"),
        act("p1", &ref_in(&out, "Go"), "submit"),
        act("p1", "", "back"),
        act("p1", "", "scroll"),
    ];
    let mut typing = act("p1", &ref_in(&out, "Search"), "type");
    if let Value::Object(m) = &mut typing {
        m.insert("text".into(), Value::from("tea\nwith a second line"));
    }
    cases.push(typing);
    for (i, input) in cases.iter().enumerate() {
        let access = wait(t.access(input, &cx("s1", &format!("a{i}"), None)).unwrap());
        let access = access.expect("resolved");
        assert_eq!(access.scope.kind, ScopeKind::Site);
        assert_eq!(access.scope.id, "example.org");
        assert_eq!(access.remember, Remember::Session);
        assert!(!access.reversible);
        assert_eq!(access.preview[0].value, "example.org");
    }
    // The typed text is shown whole.
    let last = wait(t.access(&cases[4], &cx("s1", "z", None)).unwrap()).unwrap();
    assert_eq!(
        last.preview.last().unwrap().value,
        "tea\nwith a second line"
    );
    // Open, read and close are web pages, once at a time.
    for (name, input) in [
        ("page_open", url(HOME)),
        ("page_read", Value::object([("page", Value::from("p1"))])),
        ("page_close", Value::object([("page", Value::from("p1"))])),
    ] {
        let a = wait(
            tool(&tools, name)
                .access(&input, &cx("s1", "w", None))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            (a.scope.kind, a.scope.id.as_str()),
            (ScopeKind::Web, "pages")
        );
        assert_eq!(a.remember, Remember::Once);
    }
}

#[test]
fn a_link_or_form_to_a_private_address_is_refused_when_followed() {
    let (_, _, tools) = browser();
    let opened = run(
        &tools,
        "page_open",
        &url("https://lure.example.org/"),
        &cx("s1", "o", None),
    );
    let out = text(&opened).to_owned();
    for (i, (name, action)) in [("Inside", "click"), ("Mapped", "click"), ("Send", "submit")]
        .iter()
        .enumerate()
    {
        let r = ref_in(&out, name);
        let done = run(
            &tools,
            "page_act",
            &act("p1", &r, action),
            &cx("s1", &format!("a{i}"), None),
        );
        assert_eq!(code_of(&done), Some(bcode::BLOCKED_ADDRESS), "{name}");
    }
    // The page stays where it was.
    let read = run(
        &tools,
        "page_read",
        &Value::object([("page", Value::from("p1"))]),
        &cx("s1", "r", None),
    );
    assert!(text(&read).contains("https://lure.example.org/"));
    for u in [
        "https://user@shop.example.org/",
        "https://0/",
        "https://[::]/",
    ] {
        let done = run(&tools, "page_open", &url(u), &cx("s1", u, None));
        assert_eq!(code_of(&done), Some(bcode::BLOCKED_ADDRESS), "{u}");
    }
}

#[test]
fn a_purge_drops_an_action_that_was_allowed_but_had_not_run() {
    let (surface, kit, tools) = browser();
    let opened = run(&tools, "page_open", &url(HOME), &cx("s1", "o", None));
    let link = ref_in(text(&opened), "Checkout");
    let t = tool(&tools, "page_act");
    let input = act("p1", &link, "click");
    let mine = cx("s1", "pending", None);
    wait(t.access(&input, &mine).unwrap()).expect("resolved");
    let ids = [SessionId::from("s1")];
    wait(Box::pin(kit.forget(&ids)));
    assert_eq!(surface.profiles(), 0);
    let ToolOutput::Done(done) = wait(t.call(&input, &mine)) else {
        panic!()
    };
    assert_eq!(code_of(&done), Some("tool.unresolved"));
    assert!(surface.pages(&SessionId::from("s1")).is_empty());
    // A session that opens again starts a fresh profile.
    let again = run(&tools, "page_open", &url(HOME), &cx("s1", "o2", None));
    assert_eq!(code_of(&again), None);
}

/// The text of a page result after its head line, its address and the
/// line that says which part it is, without the open pages.
fn page_body(out: &str, lead: bool) -> String {
    let skip = if lead { 4 } else { 3 };
    let rest: Vec<&str> = out.split_inclusive('\n').skip(skip).collect();
    let rest = rest.concat();
    let end = rest.rfind("Open pages:").unwrap_or(rest.len());
    rest[..end].to_owned()
}

#[test]
fn a_page_shown_in_parts_by_an_action_is_read_on_without_a_gap() {
    let surface = Arc::new(ScriptedSurface::new());
    let mut doc = Doc::new("Long").button(&"B".repeat(150), None);
    for i in 0..200 {
        doc = doc.text(&format!("Paragraph {i} with some words to fill the line."));
    }
    surface.serve("https://long.example.org/page", doc);
    // An action that leads to the long page shows its first part.
    let start = Doc::new("Long").button(&"B".repeat(150), Some("https://long.example.org/page"));
    surface.serve("https://long.example.org/", start);
    let tools = BrowserKit::new(surface.clone()).tools();
    let opened = run(
        &tools,
        "page_open",
        &url("https://long.example.org/"),
        &cx("s1", "o", None),
    );
    assert_eq!(code_of(&opened), None);
    let button = ref_in(text(&opened), "BBBB");
    let scrolled = run(
        &tools,
        "page_act",
        &act("p1", &button, "click"),
        &cx("s1", "a", None),
    );
    let whole = wait(surface.read(&SessionId::from("s1"), "p1"))
        .unwrap()
        .text;
    let first = text(&scrolled);
    assert!(first.contains("Go on with page_read, part = 2."), "{first}");
    let mut got = page_body(first, true);
    for part in 2u64.. {
        let input = Value::object([("page", Value::from("p1")), ("part", Value::from(part))]);
        let done = run(
            &tools,
            "page_read",
            &input,
            &cx("s1", &format!("r{part}"), None),
        );
        let out = text(&done);
        got.push_str(&page_body(out, false));
        if out.contains("the last.") {
            break;
        }
    }
    assert_eq!(got, whole);
}
