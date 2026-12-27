// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit's two tools over the fakes, and the search contract.

use harness_core::access::Access;
use harness_core::kits::web_errors as code;
use harness_core::*;
use harness_toolkit::files::contract::wait;
use harness_toolkit::web::contract;
use harness_toolkit::web::{FakeEgress, FakeSearch, WebKit, MAX_RESULTS, PUBLIC};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

const HITS: &[(&str, &str, &str)] = &[
    (
        "Green tea",
        "https://tea.example.org/green",
        "Green tea is steamed, not fired.",
    ),
    (
        "Black tea",
        "https://tea.example.org/black",
        "Black tea is fully oxidised.",
    ),
    (
        "Tea ware",
        "https://pots.example.org/",
        "Teapots for green and black tea.",
    ),
    (
        "Oolong tea",
        "https://tea.example.org/oolong",
        "Between green and black tea.",
    ),
    (
        "White tea",
        "https://tea.example.org/white",
        "The least processed tea.",
    ),
    (
        "Tea history",
        "https://tea.example.org/history",
        "Tea through the centuries.",
    ),
    ("Coffee", "https://coffee.example.org/", "Not this."),
];

#[test]
fn the_fake_search_passes_the_contract() {
    contract::search(&FakeSearch::new(HITS), "tea");
    let ran = contract::search_rows(|| FakeSearch::new(&[]));
    ran.assert_complete(contract::SEARCH_ROWS, &[]);
    assert_eq!(ran.rows, contract::SEARCH_ROWS);
}

struct Kit {
    web: Arc<FakeEgress>,
    search: Arc<FakeSearch>,
    kit: Arc<WebKit>,
    tools: Vec<Arc<dyn Tool>>,
}

fn kit() -> Kit {
    let web = Arc::new(FakeEgress::new());
    let search = Arc::new(FakeSearch::new(HITS));
    let kit = WebKit::new(web.clone(), Some(search.clone()));
    let tools = kit.tools();
    Kit {
        web,
        search,
        kit,
        tools,
    }
}

fn cx(call: &str, cap: Option<usize>) -> ToolCtx {
    ToolCtx {
        session: SessionId::from("s1"),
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

fn args<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::object(pairs)
}

fn url(u: &str) -> Value {
    args([("url", Value::from(u))])
}

/// Resolve, then run: what the host does with an allowed call.
fn run(k: &Kit, name: &str, input: &Value, cx: &ToolCtx) -> (Option<Access>, ToolDone) {
    let t = k.tools.iter().find(|t| t.spec().name == name).unwrap();
    match wait(t.access(input, cx).expect("a kit tool resolves")) {
        Err(done) => (None, done),
        Ok(access) => match wait(t.call(input, cx)) {
            ToolOutput::Done(d) => (Some(access), d),
            ToolOutput::Ask(_) => panic!("web tools never ask"),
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

#[test]
fn without_a_provider_there_is_no_search_tool() {
    let names = |tools: Vec<Arc<dyn Tool>>| tools.iter().map(|t| t.spec().name).collect::<Vec<_>>();
    let web: Arc<FakeEgress> = Arc::new(FakeEgress::new());
    assert_eq!(names(WebKit::new(web.clone(), None).tools()), ["read_url"]);
    let search = Arc::new(FakeSearch::new(HITS));
    assert_eq!(
        names(WebKit::new(web, Some(search)).tools()),
        ["read_url", "web_search"]
    );
    for t in kit().tools {
        let spec = t.spec();
        assert_eq!(t.kit().map(|m| m.kit), Some("web"));
        assert!(spec.effects.contains(&Effect::ActsOutward));
        assert!(spec.effects.contains(&Effect::IngestsUntrustedContent));
        assert_eq!(spec.scope, Some(ScopeKind::Web));
    }
}

#[test]
fn read_url_reads_a_page_and_says_what_it_touched() {
    let k = kit();
    k.web.serve(
        "https://example.org/tea",
        "Tea",
        "Tea is a drink.\nIt is old.\n",
    );
    let (access, done) = run(
        &k,
        "read_url",
        &url("https://Example.org/tea#history"),
        &cx("c1", None),
    );
    let access = access.expect("resolved");
    assert_eq!(access.scope.kind, ScopeKind::Web);
    assert_eq!(
        (access.scope.id.as_str(), access.scope.label.as_str()),
        ("pages", "Web pages")
    );
    assert_eq!(access.preview.len(), 1);
    assert_eq!(access.preview[0].value, "https://example.org/tea");
    assert!(!access.reversible && !access.confined);
    assert_eq!(access.remember, Remember::Once);
    assert_eq!(access.effects, None);
    assert_eq!(
        text(&done),
        "Tea\nhttps://example.org/tea\nTea is a drink.\nIt is old.\n"
    );
    let meta = done.meta.expect("meta");
    assert_eq!(meta.get("scope").and_then(Value::as_str), Some("pages"));
    assert_eq!(meta.get("backend").and_then(Value::as_str), Some("host"));
    assert_eq!(
        meta.get("address").and_then(Value::as_str),
        Some("https://example.org/tea")
    );
    assert_eq!(meta.get("chosen_by").and_then(Value::as_str), Some("model"));
    // An empty page and a page with no title still read.
    k.web.serve("https://example.org/empty", "", "");
    let (_, done) = run(
        &k,
        "read_url",
        &url("https://example.org/empty"),
        &cx("c2", None),
    );
    assert_eq!(
        text(&done),
        "https://example.org/empty\nThe page has no readable text.\n"
    );
}

#[test]
fn every_web_error_is_a_result() {
    let k = kit();
    k.web
        .redirect("https://example.org/in", "https://10.0.0.1/");
    k.web.point("inside.example", &["192.168.0.9"]);
    k.web.serve("https://example.org/no", "No", "Members.\n");
    k.web.disallow("https://example.org/no");
    k.web.oversized("https://example.org/big");
    k.web.binary("https://example.org/bin");
    let rows = [
        ("ftp://example.org/", code::INSECURE, false),
        ("https://exa mple.org/", code::FAILED, false),
        ("https://user@example.org/", code::FAILED, false),
        ("https://127.0.0.1/", code::BLOCKED_ADDRESS, false),
        ("https://[2606::1]evil.example/", code::FAILED, false),
        ("https://192.88.99.1/", code::BLOCKED_ADDRESS, false),
        // A name is looked up only when the call runs.
        ("https://inside.example/", code::BLOCKED_ADDRESS, true),
        ("https://example.org/in", code::BLOCKED_ADDRESS, true),
        ("https://example.org/no", code::DISALLOWED, true),
        ("https://example.org/big", code::TOO_LARGE, true),
        ("https://example.org/bin", code::NOT_TEXT, true),
        ("https://example.org/none", code::FAILED, true),
    ];
    for (i, (address, want, resolves)) in rows.iter().enumerate() {
        let (access, done) = run(&k, "read_url", &url(address), &cx(&format!("c{i}"), None));
        assert_eq!(access.is_some(), *resolves, "{address}");
        assert_eq!(code_of(&done), Some(*want), "{address}");
        assert_eq!(done.outcome, ToolOutcome::Error);
        assert!(text(&done).ends_with('.'), "{address}: one sentence");
    }
}

#[test]
fn missing_and_malformed_fields_are_results() {
    let k = kit();
    k.web.serve("https://example.org/", "Example", "Hello.\n");
    let bad = [
        ("read_url", args([])),
        ("read_url", url("")),
        ("read_url", url("   ")),
        ("read_url", args([("url", Value::from(7u64))])),
        (
            "read_url",
            args([
                ("url", Value::from("https://example.org/")),
                ("part", Value::from(0u64)),
            ]),
        ),
        (
            "read_url",
            args([
                ("url", Value::from("https://example.org/")),
                ("part", Value::from("2")),
            ]),
        ),
        (
            "read_url",
            args([
                ("url", Value::from("https://example.org/")),
                ("part", Value::from(-1i64)),
            ]),
        ),
        (
            "read_url",
            args([
                ("url", Value::from("https://example.org/")),
                ("part", Value::Bool(true)),
            ]),
        ),
        ("web_search", args([])),
        ("web_search", args([("query", Value::from(" "))])),
        ("web_search", args([("query", Value::Bool(true))])),
    ];
    for (i, (name, input)) in bad.iter().enumerate() {
        let (access, done) = run(&k, name, input, &cx(&format!("c{i}"), None));
        assert!(access.is_none(), "{name} {input:?}");
        assert_eq!(code_of(&done), Some("tool.input"), "{name} {input:?}");
    }
    // A part past the end is a result that says how many there are.
    let input = args([
        ("url", Value::from("https://example.org/")),
        ("part", Value::from(2u64)),
    ]);
    let (_, done) = run(&k, "read_url", &input, &cx("p", None));
    assert_eq!(code_of(&done), Some("tool.input"));
    assert_eq!(text(&done), "The page has one part; leave part out.");
    assert!(k.web.connections().len() == 1);
}

/// Crawler rules: an address the model chose is checked; the same
/// address written by the person is not, and only that address.
#[test]
fn crawler_rules_are_skipped_only_for_an_address_the_person_wrote() {
    let k = kit();
    for path in ["members", "other"] {
        let address = format!("https://example.org/{path}");
        k.web.serve(&address, "Members", "For members.\n");
        k.web.disallow(&address);
    }
    let members = url("https://example.org/members");
    let (_, done) = run(&k, "read_url", &members, &cx("c1", None));
    assert_eq!(code_of(&done), Some(code::DISALLOWED));
    assert!(text(&done).contains("can ask for it themselves"));

    k.kit.said(
        &SessionId::from("s1"),
        "Please read https://example.org/members.",
    );
    let (_, done) = run(&k, "read_url", &members, &cx("c2", None));
    assert_eq!(code_of(&done), None);
    assert!(text(&done).ends_with("For members.\n"));
    let by = done
        .meta
        .as_ref()
        .and_then(|m| m.get("chosen_by"))
        .and_then(Value::as_str);
    assert_eq!(by, Some("person"));
    // The same address in other spellings is still the person's.
    let (_, done) = run(
        &k,
        "read_url",
        &url("HTTPS://EXAMPLE.org:443/members#top"),
        &cx("c3", None),
    );
    assert_eq!(code_of(&done), None);

    // Another address on the site, another session, and an address that
    // only shares a prefix are the model's choice.
    let (_, done) = run(
        &k,
        "read_url",
        &url("https://example.org/other"),
        &cx("c4", None),
    );
    assert_eq!(code_of(&done), Some(code::DISALLOWED));
    let other = ToolCtx {
        session: SessionId::from("s2"),
        ..cx("c5", None)
    };
    let (_, done) = run(&k, "read_url", &members, &other);
    assert_eq!(code_of(&done), Some(code::DISALLOWED));
    k.web
        .serve("https://example.org/members/list", "List", "Names.\n");
    k.web.disallow("https://example.org/members/list");
    let (_, done) = run(
        &k,
        "read_url",
        &url("https://example.org/members/list"),
        &cx("c6", None),
    );
    assert_eq!(code_of(&done), Some(code::DISALLOWED));

    // A purged session's addresses are forgotten.
    k.kit.forget(&[SessionId::from("s1")]);
    assert!(!k
        .kit
        .wrote(&SessionId::from("s1"), "https://example.org/members"));
    let (_, done) = run(&k, "read_url", &members, &cx("c7", None));
    assert_eq!(code_of(&done), Some(code::DISALLOWED));
}

/// Resolving a call looks nothing up: a call that is then denied, or
/// refused for its address, has sent no name anywhere. The one lookup is
/// made when the call runs.
#[test]
fn a_call_that_does_not_run_looks_no_name_up() {
    let k = kit();
    k.web.serve("https://example.org/tea", "Tea", "Tea.\n");
    let t = &k.tools[0];
    // Resolved, shown to the person, and never run: a denied call.
    let secret = url("https://the-secret-words.leak.example/x");
    let access = wait(t.access(&secret, &cx("c1", None)).unwrap()).expect("resolved");
    assert_eq!(
        access.preview[0].value,
        "https://the-secret-words.leak.example/x"
    );
    // Refused while resolving.
    for refused in [
        "https://10.0.0.1/",
        "https://printer.local/",
        "ftp://plain.example/",
        "https://[2606::1]leak.example/",
    ] {
        wait(t.access(&url(refused), &cx("c2", None)).unwrap()).expect_err(refused);
    }
    assert_eq!(k.web.lookups(), [""; 0]);
    assert!(k.web.connections().is_empty());
    // An allowed call looks its name up once, when it runs.
    let (_, done) = run(
        &k,
        "read_url",
        &url("https://example.org/tea"),
        &cx("c3", None),
    );
    assert_eq!(code_of(&done), None);
    assert_eq!(k.web.lookups(), ["example.org"]);
}

/// The run checks the address once and fetches from what it checked: a
/// name pointed at a private address after the check is not followed
/// there.
#[test]
fn the_run_reads_from_the_address_it_checked() {
    let k = kit();
    k.web.serve("https://moved.example/", "Moved", "Here.\n");
    k.web.point("moved.example", &[PUBLIC]);
    let (_, done) = run(
        &k,
        "read_url",
        &url("https://moved.example/"),
        &cx("c1", None),
    );
    assert_eq!(code_of(&done), None);
    assert_eq!(
        k.web.connections(),
        [("moved.example".to_owned(), PUBLIC.to_owned())]
    );
    assert_eq!(k.web.lookups(), ["moved.example"]);
    // A call that was never resolved, or resolved for another app or
    // call, does not run.
    let t = &k.tools[0];
    let ToolOutput::Done(done) = wait(t.call(&url("https://moved.example/"), &cx("c9", None)))
    else {
        panic!()
    };
    assert_eq!(code_of(&done), Some("tool.unresolved"));
    k.web.point("moved.example", &[PUBLIC]);
    let mine = cx("c10", None);
    wait(t.access(&url("https://moved.example/"), &mine).unwrap()).expect("resolved");
    let theirs = ToolCtx {
        app: AppId::from("notes"),
        ..mine
    };
    let ToolOutput::Done(done) = wait(t.call(&url("https://moved.example/"), &theirs)) else {
        panic!()
    };
    assert_eq!(code_of(&done), Some("tool.unresolved"));
    assert_eq!(k.web.connections().len(), 1);
}

/// Invariant 9: a result never exceeds its cap, and the parts cover the
/// whole text with no gap and no overlap.
#[test]
fn parts_fit_the_cap_and_cover_the_page() {
    let mut body = String::new();
    for i in 0..400 {
        body.push_str(&format!("Line {i}: é{}\n", "word ".repeat(i % 23)));
    }
    body.push_str(&"x".repeat(5000));
    for cap in [
        None,
        Some(0),
        Some(1024),
        Some(1500),
        Some(2048),
        Some(16 * 1024),
    ] {
        let k = kit();
        k.web
            .serve("https://example.org/long", &"Long title ".repeat(40), &body);
        let limit = cap.unwrap_or(8 * 1024).max(1024);
        let mut whole = String::new();
        let mut part = 1u64;
        loop {
            let input = args([
                ("url", Value::from("https://example.org/long")),
                ("part", Value::from(part)),
            ]);
            let (_, done) = run(&k, "read_url", &input, &cx(&format!("c{part}"), cap));
            assert_eq!(code_of(&done), None, "part {part}");
            let out = text(&done);
            assert!(out.len() <= limit, "{} over {limit}", out.len());
            let mut lines = out.splitn(4, '\n');
            let (title, address, where_) = (
                lines.next().unwrap(),
                lines.next().unwrap(),
                lines.next().unwrap(),
            );
            assert!(title.starts_with("Long title") && title.len() <= 120);
            assert_eq!(address, "https://example.org/long");
            whole.push_str(lines.next().unwrap());
            if where_.ends_with("the last.") {
                break;
            }
            assert_eq!(
                where_.rsplit("part = ").next(),
                Some(format!("{}.", part + 1).as_str())
            );
            part += 1;
        }
        assert_eq!(whole, body, "cap {cap:?}");
        // Later parts come from the session's copy of the page.
        assert_eq!(k.web.connections().len(), 1);
        // The part after the last is a result that says so.
        let input = args([
            ("url", Value::from("https://example.org/long")),
            ("part", Value::from(part + 1)),
        ]);
        let (_, done) = run(&k, "read_url", &input, &cx("past", cap));
        assert_eq!(
            text(&done),
            format!("The page has {part} parts; part is 1 to {part}.")
        );
    }
}

#[test]
fn search_shows_up_to_five_results_inside_the_cap() {
    let k = kit();
    let query = args([("query", Value::from(" tea "))]);
    let (access, done) = run(&k, "web_search", &query, &cx("c1", None));
    let access = access.expect("resolved");
    assert_eq!(
        (access.scope.id.as_str(), access.scope.label.as_str()),
        ("search", "Web search")
    );
    assert_eq!(access.preview[0].value, "tea");
    assert_eq!(k.search.asked(), ["tea"]);
    let out = text(&done);
    assert!(out.starts_with("1. Green tea\n   https://tea.example.org/green\n   Green tea is steamed, not fired.\n2. Black tea\n"));
    assert_eq!(out.matches("https://").count(), MAX_RESULTS);
    assert!(!out.contains("Tea history"));
    let meta = done.meta.expect("meta");
    assert_eq!(meta.get("scope").and_then(Value::as_str), Some("search"));
    assert_eq!(meta.get("results"), Some(&Value::from(5u64)));

    let (_, none) = run(
        &k,
        "web_search",
        &args([("query", Value::from("zebra"))]),
        &cx("c2", None),
    );
    assert_eq!(text(&none), "No results for \"zebra\". Try other words.");
    assert_eq!(code_of(&none), None);

    // Long results are cut to an equal share each; the cap holds.
    let long = "word ".repeat(2000);
    let addresses: Vec<String> = (0..5)
        .map(|i| format!("https://example.org/a{i}"))
        .collect();
    let hits: Vec<(&str, &str, &str)> = addresses
        .iter()
        .map(|a| (long.as_str(), a.as_str(), long.as_str()))
        .collect();
    let search = Arc::new(FakeSearch::new(&hits));
    let tools = WebKit::new(Arc::new(FakeEgress::new()), Some(search)).tools();
    for cap in [Some(1024), None, Some(16 * 1024)] {
        let c = cx("c3", cap);
        let input = args([("query", Value::from("word"))]);
        wait(tools[1].access(&input, &c).unwrap()).expect("resolved");
        let ToolOutput::Done(done) = wait(tools[1].call(&input, &c)) else {
            panic!()
        };
        let out = text(&done);
        assert!(
            out.len() <= cap.unwrap_or(8 * 1024),
            "{} over {cap:?}",
            out.len()
        );
        assert_eq!(out.matches("   https://example.org/a").count(), 5);
    }
}
