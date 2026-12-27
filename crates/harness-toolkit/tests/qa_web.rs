// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checks of the web kit against `docs/kits-web.md`: more address
//! spellings, name answers that change, redirects, the addresses a person
//! wrote, long pages, and a provider that returns too much.

use harness_core::kits::web_errors as code;
use harness_core::*;
use harness_toolkit::files::contract::wait;
use harness_toolkit::web::address::{classify, parse, HostKind};
use harness_toolkit::web::{
    FakeEgress, SearchHit, SearchProvider, WebKit, WebResult, MAX_RESULTS, PUBLIC,
};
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

fn web() -> (Arc<FakeEgress>, Arc<WebKit>, Vec<Arc<dyn Tool>>) {
    let egress = Arc::new(FakeEgress::new());
    let kit = WebKit::new(egress.clone(), None);
    let tools = kit.tools();
    (egress, kit, tools)
}

#[test]
fn more_spellings_of_hosts_that_are_never_reached_are_blocked() {
    for host in [
        "0",
        "0x0",
        "00",
        "0x7f.0x0.0x0.0x1",
        "0177.1",
        "127.0x0.1",
        "0x100000000",
        "0xffffffffffffffffffff",
        "127.000000000000000000001",
        "169.254.0.1",
        "192.0.0.170",
        "[::ffff:a9fe:a9fe]",
        "[0:0:0:0:0:ffff:127.0.0.1]",
        "[::ffff:0:127.0.0.1]",
        "[::0.0.0.0]",
        "[::ffff:0.0.0.0]",
        "[100::1]",
        "[2002:a9fe:a9fe::]",
        "[2001:0:0:0:0:0:0:1]",
        "[64:ff9b::a9fe:a9fe]",
        "[::FFFF:7F00:1]",
        "[ff00::]",
        "LOCALHOST",
        "Foo.LocalHost.",
        "x.HOME.ARPA",
        "localhost4",
        "ip6-localhost",
    ] {
        assert_eq!(classify(host), HostKind::Blocked, "{host}");
    }
}

#[test]
fn the_ipv6_documentation_and_benchmark_ranges_are_not_public() {
    // The IPv4 side blocks the documentation and benchmark ranges; the
    // IPv6 side names documentation ranges as not public too.
    for host in [
        "[3fff::1]",
        "[3fff:fff::1]",
        "[2001:2::1]",
        "[2001:2:0:ffff::1]",
    ] {
        assert_eq!(classify(host), HostKind::Blocked, "{host}");
    }
}

#[test]
fn addresses_are_normalised_and_odd_ones_refused() {
    let same = [
        ("HTTPS://EXAMPLE.ORG/Path", "https://example.org/Path"),
        ("https://example.org:443/a", "https://example.org/a"),
        ("https://example.org:0443/a", "https://example.org/a"),
        ("https://example.org./a", "https://example.org/a"),
        ("https://example.org/a#frag", "https://example.org/a"),
        ("https://example.org?q=1", "https://example.org/?q=1"),
        ("https://example.org#x", "https://example.org/"),
        ("  https://example.org/  ", "https://example.org/"),
        (
            "https://xn--bcher-kva.example/",
            "https://xn--bcher-kva.example/",
        ),
        ("https://example.org:8443", "https://example.org:8443/"),
        (
            "https://[::ffff:8.8.8.8]:8443/x",
            "https://[::ffff:8.8.8.8]:8443/x",
        ),
        ("https://example.org/?u=a@b", "https://example.org/?u=a@b"),
    ];
    for (given, want) in same {
        assert_eq!(parse(given).map(|p| p.url), Ok(want.to_owned()), "{given}");
    }
    for (given, want) in [
        ("https:/example.org/", code::INSECURE),
        ("ftp://example.org/", code::INSECURE),
        ("//example.org/", code::FAILED),
        ("https:///example.org/", code::FAILED),
        ("https://user@example.org/", code::FAILED),
        ("https://@example.org/", code::FAILED),
        ("https://example.org@127.0.0.1/", code::FAILED),
        ("https://user:pw@example.org/", code::FAILED),
        ("https://exa%6dple.org/", code::FAILED),
        ("https://127.0.0.1%2f@example.org/", code::FAILED),
        ("https://[fe80::1%25eth0]/", code::FAILED),
        ("https://bücher.example/", code::FAILED),
        ("https://１２７.０.０.１/", code::FAILED),
        ("https://exa\u{200b}mple.org/", code::FAILED),
        ("https://example.org:65536/", code::FAILED),
        ("https://example.org:+443/", code::FAILED),
        ("https://example.org:-1/", code::FAILED),
        ("https://example.org:443:80/", code::FAILED),
        ("https://[::1]x/", code::FAILED),
        ("https://example.org\\@127.0.0.1/", code::FAILED),
    ] {
        assert_eq!(parse(given).map_err(|e| e.code), Err(want), "{given}");
    }
    // Wide and ideographic dots are dots: the host is then classified.
    let folded = parse("https://127。0。0。1/").expect("dots folded");
    assert_eq!(classify(&folded.host), HostKind::Blocked);
}

#[test]
fn a_host_with_an_empty_label_is_refused_and_reading_is_stable() {
    // `..` is refused inside a host, but the check runs after one
    // trailing dot is dropped, so `example.org..` parses as
    // `https://example.org./`, which parses again as another address.
    let read: Vec<(&str, Option<String>)> = [
        "https://example.org../",
        "https://.example.org/",
        "https://a..b/",
    ]
    .into_iter()
    .map(|given| (given, parse(given).ok().map(|p| p.url)))
    .filter(|(_, got)| got.is_some())
    .collect();
    assert!(read.is_empty(), "read as addresses: {read:?}");
}

#[test]
fn read_url_refuses_every_spelling_before_anything_is_looked_up() {
    let (egress, _, tools) = web();
    let cases = [
        ("https://0/", code::BLOCKED_ADDRESS),
        ("https://0x7f.1/", code::BLOCKED_ADDRESS),
        ("https://[::ffff:169.254.169.254]/", code::BLOCKED_ADDRESS),
        ("https://Metadata.Internal./", code::BLOCKED_ADDRESS),
        ("https://user@example.org/", code::FAILED),
        ("https://bücher.example/", code::FAILED),
        ("FTP://example.org/", code::INSECURE),
    ];
    for (i, (u, want)) in cases.iter().enumerate() {
        let done = run(
            &tools,
            "read_url",
            &url(u),
            &cx("s1", &format!("c{i}"), None),
        );
        assert_eq!(code_of(&done), Some(*want), "{u}");
    }
    assert!(egress.lookups().is_empty());
    assert!(egress.connections().is_empty());
    // A malformed part is refused before anything is looked up too.
    for part in [
        Value::from(0u64),
        Value::from(-1i64),
        Value::from(1.5f64),
        Value::from("2"),
        Value::from(true),
    ] {
        let input = Value::object([("url", Value::from("https://example.org/")), ("part", part)]);
        let done = run(&tools, "read_url", &input, &cx("s1", "p", None));
        assert_eq!(code_of(&done), Some("tool.input"));
    }
    assert!(egress.lookups().is_empty());
}

#[test]
fn a_name_that_answers_privately_later_fails_that_run_and_redirects_are_checked() {
    let (egress, _, tools) = web();
    egress.serve("https://flip.example/", "Flip", "Public.\n");
    egress.point("flip.example", &[PUBLIC]);
    let first = run(
        &tools,
        "read_url",
        &url("https://flip.example/"),
        &cx("s1", "c1", None),
    );
    assert_eq!(code_of(&first), None);
    egress.point("flip.example", &["127.0.0.1"]);
    let second = run(
        &tools,
        "read_url",
        &url("https://flip.example/"),
        &cx("s1", "c2", None),
    );
    assert_eq!(code_of(&second), Some(code::BLOCKED_ADDRESS));
    assert_eq!(egress.connections().len(), 1);

    // Answers in other spellings of a private address are blocked too.
    for (i, answer) in ["::ffff:10.0.0.1", "[::1]", "0.0.0.0", "fe80::1"]
        .iter()
        .enumerate()
    {
        let host = format!("a{i}.example");
        egress.serve(&format!("https://{host}/"), "A", "a\n");
        egress.point(&host, &[answer]);
        let done = run(
            &tools,
            "read_url",
            &url(&format!("https://{host}/")),
            &cx("s1", &host, None),
        );
        assert_eq!(code_of(&done), Some(code::BLOCKED_ADDRESS), "{answer}");
    }

    // A redirect to a private spelling, to plain text, or to a name that
    // answers privately is refused, and never connected to.
    egress.serve("https://inner.example/", "Inner", "Inner.\n");
    egress.point("inner.example", &["192.168.0.10"]);
    let before = egress.connections().len();
    for (i, (to, want)) in [
        ("https://0x7f000001/", code::BLOCKED_ADDRESS),
        ("https://[::ffff:7f00:1]/", code::BLOCKED_ADDRESS),
        ("ftp://example.org/", code::INSECURE),
        ("https://inner.example/", code::BLOCKED_ADDRESS),
        ("https://user@example.org/", code::FAILED),
    ]
    .iter()
    .enumerate()
    {
        let from = format!("https://r{i}.example/");
        egress.redirect(&from, to);
        let done = run(&tools, "read_url", &url(&from), &cx("s1", &from, None));
        assert_eq!(code_of(&done), Some(*want), "{to}");
    }
    let hops = egress.connections()[before..].to_vec();
    assert!(hops.iter().all(|(_, at)| at == PUBLIC), "{hops:?}");

    // Five redirects are followed; a sixth is not.
    for n in 0..6 {
        let next = format!("https://h{}.example/", n + 1);
        egress.redirect(&format!("https://h{n}.example/"), &next);
    }
    egress.serve("https://h5.example/", "End", "End.\n");
    egress.serve("https://h6.example/", "End", "End.\n");
    let five = run(
        &tools,
        "read_url",
        &url("https://h0.example/"),
        &cx("s1", "h0", None),
    );
    assert_eq!(code_of(&five), None);
    assert!(text(&five).contains("https://h5.example/"));
    egress.redirect("https://h5.example/", "https://h6.example/");
    let six = run(
        &tools,
        "read_url",
        &url("https://h0.example/"),
        &cx("s1", "h0b", None),
    );
    assert_eq!(code_of(&six), Some(code::FAILED));
}

#[test]
fn only_the_whole_address_the_person_wrote_is_theirs() {
    let (_, kit, _) = web();
    let s = SessionId::from("s1");
    kit.said(
        &s,
        "Read https://example.org/members-list and HTTPS://Example.ORG.:443/Docs#top, \
         and https://other.example/?next=https://example.org/secret too.",
    );
    let yes = [
        "https://example.org/members-list",
        "https://example.org/Docs",
        "https://EXAMPLE.org/Docs#elsewhere",
        "https://other.example/?next=https://example.org/secret",
    ];
    for u in yes {
        assert!(kit.wrote(&s, u), "{u}");
    }
    let no = [
        "https://example.org/members",
        "https://example.org/members-list/",
        "https://example.org/members-list?x=1",
        "https://example.org/docs",
        "https://example.org/secret",
        "https://example.org/",
        "https://example.org:8443/Docs",
    ];
    for u in no {
        assert!(!kit.wrote(&s, u), "{u}");
    }
    assert!(!kit.wrote(&SessionId::from("s2"), "https://example.org/Docs"));
    // A user name counts for nothing; a plain address is its secure form.
    kit.said(&s, "http://plain.example/ https://me@private.example/");
    assert!(kit.wrote(&s, "https://plain.example/"));
    assert!(!kit.wrote(&s, "https://private.example/"));

    // The newest 256 are kept: the oldest goes first.
    for i in 0..256 {
        kit.said(&s, &format!("https://many.example/{i}"));
    }
    assert!(!kit.wrote(&s, "https://example.org/Docs"));
    assert!(kit.wrote(&s, "https://many.example/0"));
    assert!(kit.wrote(&s, "https://many.example/255"));
    kit.forget(std::slice::from_ref(&s));
    assert!(!kit.wrote(&s, "https://many.example/255"));
}

#[test]
fn a_long_page_with_long_lines_is_read_in_parts_that_fit_and_cover_it() {
    let (egress, _, tools) = web();
    let mut body = "\u{1F600}é".repeat(20_000);
    body.push('\n');
    body.push_str(&"word ".repeat(10_000));
    let long_path = format!("https://example.org/{}", "p".repeat(2000));
    egress.serve(&long_path, &"T\u{1F600}".repeat(10_000), &body);
    egress.redirect("https://example.org/start", &long_path);
    let cap = 1024;
    let (mut whole, mut part) = (String::new(), 1u64);
    loop {
        let input = Value::object([
            ("url", Value::from("https://example.org/start")),
            ("part", Value::from(part)),
        ]);
        let done = run(
            &tools,
            "read_url",
            &input,
            &cx("s1", &format!("c{part}"), Some(cap)),
        );
        assert_eq!(code_of(&done), None, "part {part}");
        let out = text(&done);
        assert!(out.len() <= cap, "part {part}: {}", out.len());
        let mut lines = out.splitn(4, '\n');
        let (title, address, line) = (lines.next(), lines.next(), lines.next().unwrap());
        assert!(title.unwrap().len() <= 120 && address.unwrap().len() <= 300);
        whole.push_str(lines.next().unwrap_or(""));
        if line.ends_with("the last.") {
            break;
        }
        part += 1;
    }
    assert_eq!(whole, body);
    let meta = run(
        &tools,
        "read_url",
        &url("https://example.org/start"),
        &cx("s1", "m", None),
    );
    let address = meta.meta.as_ref().and_then(|m| m.get("address"));
    assert_eq!(address.and_then(Value::as_str), Some(long_path.as_str()));
}

/// A provider that ignores `max` and gives huge fields.
struct Flood;

impl SearchProvider for Flood {
    fn search<'a>(
        &'a self,
        _: &'a AppId,
        _: &'a str,
        _: usize,
    ) -> harness_core::future::BoxFuture<'a, WebResult<Vec<SearchHit>>> {
        let hit = |i: usize| SearchHit {
            title: format!("Title {i} {}", "\u{1F600}".repeat(3000)),
            address: format!("https://example.org/{i}/{}", "a".repeat(2000)),
            snippet: "snip ".repeat(4000),
            published: None,
        };
        Box::pin(async move { Ok((0..50).map(hit).collect()) })
    }
}

#[test]
fn a_search_shows_at_most_five_results_whatever_the_provider_gives() {
    let kit = WebKit::new(Arc::new(FakeEgress::new()), Some(Arc::new(Flood)));
    let tools = kit.tools();
    for cap in [None, Some(0), Some(1024), Some(1500), Some(4096)] {
        let q = Value::object([("query", Value::from("q ".repeat(250)))]);
        let done = run(&tools, "web_search", &q, &cx("s1", "c1", cap));
        assert_eq!(code_of(&done), None);
        let out = text(&done);
        assert!(
            out.len() <= cap.unwrap_or(8192).max(1024),
            "{cap:?}: {}",
            out.len()
        );
        let n = out
            .lines()
            .filter(|l| l.starts_with(char::is_numeric))
            .count();
        assert_eq!(n, MAX_RESULTS);
        let results = done.meta.as_ref().and_then(|m| m.get("results"));
        assert_eq!(results, Some(&Value::from(MAX_RESULTS as u64)));
    }
}
