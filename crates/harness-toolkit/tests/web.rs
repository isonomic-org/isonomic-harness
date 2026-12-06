// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit: the address classifier as a table, the egress and search
//! contracts over the fakes, a canary that looks a name up again and must
//! fail, and the two tools over the fakes.

use harness_core::access::Access;
use harness_core::kits::web_errors as code;
use harness_core::*;
use harness_toolkit::files::contract::wait;
use harness_toolkit::web::address::{addresses_in, classify, parse, v4, v6, HostKind};
use harness_toolkit::web::contract::{self, Bench, BLOCKED};
use harness_toolkit::web::{
    Checked, Chosen, Egress, FakeEgress, FakeSearch, Page, WebKit, WebResult, MAX_RESULTS, PUBLIC,
};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

#[test]
fn the_classifier_over_a_table() {
    use HostKind::{Blocked, Name, Public};
    let rows: &[(&str, HostKind)] = &[
        // Names.
        ("example.org", Name),
        ("EXAMPLE.org.", Name),
        ("a.b.c.example.co.uk", Name),
        ("localhost", Blocked),
        ("foo.localhost", Blocked),
        ("printer.local", Blocked),
        ("db.internal", Blocked),
        ("router.home.arpa", Blocked),
        ("intranet", Blocked),
        ("", Blocked),
        // IPv4, plain.
        ("93.184.215.14", Public),
        ("8.8.8.8", Public),
        ("1.1.1.1", Public),
        ("0.0.0.0", Blocked),
        ("10.1.2.3", Blocked),
        ("100.64.0.1", Blocked),
        ("100.63.255.255", Public),
        ("100.128.0.1", Public),
        ("127.0.0.1", Blocked),
        ("127.255.255.254", Blocked),
        ("169.254.169.254", Blocked),
        ("172.15.255.255", Public),
        ("172.16.0.1", Blocked),
        ("172.31.255.255", Blocked),
        ("172.32.0.1", Public),
        ("192.0.0.8", Blocked),
        ("192.0.2.1", Blocked),
        ("192.168.0.1", Blocked),
        ("192.169.0.1", Public),
        ("198.18.0.1", Blocked),
        ("198.19.255.255", Blocked),
        ("198.51.100.7", Blocked),
        ("203.0.113.7", Blocked),
        ("224.0.0.1", Blocked),
        ("240.0.0.1", Blocked),
        ("255.255.255.255", Blocked),
        // IPv4, numeric spellings.
        ("2130706433", Blocked),
        ("0x7f000001", Blocked),
        ("0x7F.0.0.1", Blocked),
        ("0177.0.0.1", Blocked),
        ("017700000001", Blocked),
        ("127.1", Blocked),
        ("127.0.1", Blocked),
        ("10.257", Blocked),
        ("0xa.0.0.1", Blocked),
        ("3232235777", Blocked),
        ("134744072", Public),
        ("0x08080808", Public),
        ("010.010.010.010", Public),
        ("8.8.2056", Public),
        // Numbers that are no address.
        ("1.2.3.4.5", Blocked),
        ("256.1.1.1", Blocked),
        ("4294967296", Blocked),
        ("1.2.3.08", Blocked),
        ("example.0x7f", Blocked),
        ("example.1", Blocked),
        // IPv6.
        ("[2606:4700:4700::1111]", Public),
        ("2606:4700:4700::1111", Public),
        ("[::]", Blocked),
        ("[::1]", Blocked),
        ("::1", Blocked),
        ("[0:0:0:0:0:0:0:1]", Blocked),
        ("[fe80::1]", Blocked),
        ("[febf::1]", Blocked),
        ("[fec0::1]", Blocked),
        ("[fc00::1]", Blocked),
        ("[fdff::1]", Blocked),
        ("[ff02::1]", Blocked),
        ("[2001:db8::1]", Blocked),
        ("[2001::1]", Blocked),
        ("[4000::1]", Blocked),
        ("[fe80::1%eth0]", Blocked),
        ("[1::2::3]", Blocked),
        ("[12345::1]", Blocked),
        ("[::1", Blocked),
        // Mapped and embedded addresses follow the address they carry.
        ("[::ffff:127.0.0.1]", Blocked),
        ("[::ffff:7f00:1]", Blocked),
        ("[::ffff:10.0.0.1]", Blocked),
        ("[::ffff:8.8.8.8]", Public),
        ("[::127.0.0.1]", Blocked),
        ("[::8.8.8.8]", Public),
        ("[64:ff9b::7f00:1]", Blocked),
        ("[64:ff9b::808:808]", Public),
        ("[64:ff9b:1::808:808]", Blocked),
        ("[2002:7f00:1::]", Blocked),
        ("[2002:a00:1::1]", Blocked),
        ("[2002:808:808::1]", Public),
    ];
    for (host, want) in rows {
        assert_eq!(classify(host), *want, "{host}");
    }
    assert_eq!(v4("0x7f.1"), Some([127, 0, 0, 1]));
    assert_eq!(v4("1.2.3"), Some([1, 2, 0, 3]));
    assert_eq!(
        v6("::ffff:1.2.3.4").map(|a| a[10..].to_vec()),
        Some(vec![255, 255, 1, 2, 3, 4])
    );
    assert_eq!(v6("1:2:3:4:5:6:7"), None);
    assert_eq!(v6("1:2:3:4:5:6:7:8:9"), None);
    assert_eq!(v6("::1.2.3"), None);
    assert_eq!(v6("::0x1.2.3.4"), None);
}

#[test]
fn addresses_are_read_apart() {
    let ok = |url: &str| parse(url).map(|p| (p.url, p.host, p.port));
    let got = |url: &str, host: &str, port: u16| Ok((url.to_owned(), host.to_owned(), port));
    assert_eq!(
        ok("https://Example.ORG"),
        got("https://example.org/", "example.org", 443)
    );
    assert_eq!(
        ok(" HTTPS://example.org:8443/a/B?q=1#frag "),
        got("https://example.org:8443/a/B?q=1", "example.org", 8443)
    );
    assert_eq!(
        ok("https://example.org.?q"),
        got("https://example.org/?q", "example.org", 443)
    );
    assert_eq!(
        ok("https://[::1]:8443/x"),
        got("https://[::1]:8443/x", "[::1]", 8443)
    );
    assert_eq!(
        ok("https://example.org:443/"),
        got("https://example.org/", "example.org", 443)
    );
    for url in [
        "http://example.org/",
        "ftp://example.org",
        "example.org",
        "//example.org",
        "",
    ] {
        assert_eq!(parse(url).map_err(|e| e.code), Err(code::INSECURE), "{url}");
    }
    for url in [
        "https://",
        "https:///path",
        "https://user@example.org/",
        "https://user:pass@example.org/",
        "https://example.org:0/",
        "https://example.org:99999/",
        "https://example.org:+80/",
        "https://example.org:x/",
        "https://exa mple.org/",
        "https://example.org/a b",
        "https://example.org\\@evil.example/",
        "https://example..org/",
        "https://[::1/",
        "https://exa_mple!.org/",
    ] {
        assert_eq!(parse(url).map_err(|e| e.code), Err(code::FAILED), "{url}");
    }
    // Every blocked row of the contract is blocked by the classifier too.
    for url in BLOCKED {
        let host = parse(url).expect("a well-formed address").host;
        assert_eq!(classify(&host), HostKind::Blocked, "{url}");
    }
}

/// The parser and the classifier never panic, whatever they are given.
#[test]
fn hostile_text_never_panics() {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let alphabet: Vec<char> = "https://[]:.@%#?\\0123456789abcdefxX-_ \t\né\u{1F600}"
        .chars()
        .collect();
    for _ in 0..20_000 {
        let mut text = String::new();
        if seed % 3 != 0 {
            text.push_str("https://");
        }
        for _ in 0..(seed % 24) {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            text.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
        }
        if let Ok(p) = parse(&text) {
            // What parses is stable, and its host classifies.
            assert_eq!(parse(&p.url).map(|q| q.url), Ok(p.url.clone()), "{text:?}");
            let _ = classify(&p.host);
        }
        let _ = classify(&text);
        let _ = addresses_in(&text);
    }
}

#[test]
fn addresses_in_a_message() {
    let text = "See https://example.org/a, (https://example.org/b) and <https://Example.org/c?x=1>. \
                Not http://example.org/d or https://user@example.org/e. Again: https://example.org/a.";
    assert_eq!(
        addresses_in(text),
        [
            "https://example.org/a",
            "https://example.org/b",
            "https://example.org/c?x=1"
        ]
    );
    assert_eq!(
        addresses_in("https://en.example.org/wiki/Tea_(drink)."),
        ["https://en.example.org/wiki/Tea_(drink)"]
    );
    assert!(addresses_in("no address here").is_empty());
}

#[test]
fn the_fake_egress_passes_the_contract() {
    contract::egress(FakeEgress::new);
}

/// A fetcher that looks the name up again as it reads, where the
/// contract says it must use the address that was checked.
struct LooksUpAgain(FakeEgress);

impl Egress for LooksUpAgain {
    fn check<'a>(
        &'a self,
        app: &'a AppId,
        url: &'a str,
    ) -> future::BoxFuture<'a, WebResult<Checked>> {
        self.0.check(app, url)
    }
    fn read<'a>(
        &'a self,
        at: &'a Checked,
        chosen: Chosen,
    ) -> future::BoxFuture<'a, WebResult<Page>> {
        Box::pin(async move {
            let again = self.0.check(&at.app, &at.url).await?;
            self.0.read(&again, chosen).await
        })
    }
}

impl Bench for LooksUpAgain {
    fn serve(&self, url: &str, title: &str, text: &str) {
        self.0.serve(url, title, text);
    }
    fn redirect(&self, from: &str, to: &str) {
        self.0.redirect(from, to);
    }
    fn oversized(&self, url: &str) {
        self.0.oversized(url);
    }
    fn binary(&self, url: &str) {
        self.0.binary(url);
    }
    fn disallow(&self, url: &str) {
        self.0.disallow(url);
    }
    fn point(&self, host: &str, answers: &[&str]) {
        self.0.point(host, answers);
    }
    fn connections(&self) -> Vec<(String, String)> {
        self.0.connections()
    }
}

#[test]
fn a_fetcher_that_looks_the_name_up_again_fails_the_contract() {
    let broken = std::panic::catch_unwind(|| contract::egress(|| LooksUpAgain(FakeEgress::new())));
    assert!(broken.is_err(), "the canary passed the egress contract");
}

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
        ("http://example.org/", code::INSECURE, false),
        ("example.org", code::INSECURE, false),
        ("https://user@example.org/", code::FAILED, false),
        ("https://127.0.0.1/", code::BLOCKED_ADDRESS, false),
        ("https://inside.example/", code::BLOCKED_ADDRESS, false),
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
    assert!(text(&done).contains("ask for it by its address"));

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

/// The run fetches from the address its access checked: a name pointed
/// at a private address after the check is not followed there.
#[test]
fn the_run_uses_the_address_the_access_checked() {
    let k = kit();
    k.web.serve("https://moved.example/", "Moved", "Here.\n");
    k.web.point("moved.example", &[PUBLIC, "10.0.0.5"]);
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
        let parts = k.web.connections().len() as u64;
        assert_eq!(parts, part);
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
    let hits: Vec<(&str, &str, &str)> = (0..5)
        .map(|_| (long.as_str(), "https://example.org/a", long.as_str()))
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
        assert_eq!(out.matches("   https://example.org/a\n").count(), 5);
    }
}
