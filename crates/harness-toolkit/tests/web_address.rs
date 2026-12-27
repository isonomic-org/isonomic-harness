// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit's rules: the address classifier as a table, the parser,
//! both under hostile text, the egress contract over the fake, and a
//! canary that looks a name up again and must fail it.

use harness_core::kits::web_errors as code;
use harness_core::*;
use harness_toolkit::web::address::{addresses_in, classify, parse, v4, v6, HostKind};
use harness_toolkit::web::contract::{self, Bench, BLOCKED};
use harness_toolkit::web::{Checked, Chosen, Egress, FakeEgress, Page, WebResult};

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
        ("192.88.98.255", Public),
        ("192.88.99.0", Blocked),
        ("192.88.99.1", Blocked),
        ("192.88.99.255", Blocked),
        ("192.88.100.0", Public),
        ("[2002:c058:6301::1]", Blocked),
        ("[::ffff:192.88.99.1]", Blocked),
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
        ("[3fff::1]", Blocked),
        ("[3fff:fff::1]", Blocked),
        ("[3fff:1000::1]", Public),
        ("[2001:2::1]", Blocked),
        ("[2001:2:1::1]", Public),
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
    let got = |url: &str, host: &str, port: u16| {
        let port = Some(port).filter(|p| *p != 443);
        Ok((url.to_owned(), host.to_owned(), port))
    };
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
    // An empty label is no host; one trailing dot is the root.
    for bad in [
        "https://example.org../",
        "https://.example.org/",
        "https://a..b/",
        "https://./",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    assert_eq!(
        ok("https://[::1]:8443/x"),
        got("https://[::1]:8443/x", "[::1]", 8443)
    );
    assert_eq!(
        ok("https://[2606::1]"),
        got("https://[2606::1]/", "[2606::1]", 443)
    );
    assert_eq!(
        ok("https://[2606::1]:/x"),
        got("https://[2606::1]/x", "[2606::1]", 443)
    );
    assert_eq!(
        ok("https://example.org:443/"),
        got("https://example.org/", "example.org", 443)
    );
    // Plain and bare addresses are read over https.
    for url in ["http://example.org/", "HTTP://example.org", "example.org"] {
        let p = parse(url).expect("upgraded");
        assert_eq!(
            (p.url.as_str(), p.upgraded),
            ("https://example.org/", true),
            "{url}"
        );
    }
    assert!(!parse("https://example.org/").expect("secure").upgraded);
    for url in [
        "ftp://example.org",
        "file:///etc/passwd",
        "javascript:alert(1)",
    ] {
        assert_eq!(parse(url).map_err(|e| e.code), Err(code::INSECURE), "{url}");
    }
    assert_eq!(parse("").map_err(|e| e.code), Err("tool.input"));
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
        "https://[2606::1]evil.example/",
        "https://[2606::1]8443/",
        "https://[2606::1].example.org/",
        "https://[2606::1]:8443x/",
        "https://[2606::1]]/",
        "https://[[2606::1]/",
        "https://[2606::1][::2]/",
        "https://example.org]/",
        "https://exa[mple.org/",
        "https://2606::1/",
        "https://a:b:443/",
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
            "https://example.org/c?x=1",
            "https://example.org/d"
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
    let ran = contract::egress(FakeEgress::new);
    ran.assert_complete(contract::EGRESS_ROWS, &[]);
    assert_eq!(ran.rows, contract::EGRESS_ROWS);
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
    fn serve_html(&self, url: &str, html: &str) {
        self.0.serve_html(url, html);
    }
    fn serve_raw(&self, url: &str, kind: Option<&str>, bytes: u64, declare: bool) {
        self.0.serve_raw(url, kind, bytes, declare);
    }
    fn status(&self, url: &str, code: u16) {
        self.0.status(url, code);
    }
    fn rules(&self, host: &str, code: u16, text: &str) {
        self.0.rules(host, code, text);
    }
    fn body_sent(&self, url: &str) -> u64 {
        self.0.body_sent(url)
    }
    fn lookups(&self) -> Vec<String> {
        self.0.lookups()
    }
    fn save_into(&self) -> Option<std::sync::Arc<dyn harness_toolkit::files::FileSystem>> {
        None
    }
    fn saved(&self, _: &str, _: &str) -> Option<u64> {
        None
    }
}

#[test]
fn a_fetcher_that_looks_the_name_up_again_fails_the_contract() {
    let broken = std::panic::catch_unwind(|| contract::egress(|| LooksUpAgain(FakeEgress::new())));
    let payload = broken.expect_err("the canary passed the egress contract");
    let text = payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    let case = "a_name_pointed_elsewhere_after_the_check_the_read_still_goes";
    assert!(text.starts_with(case), "{text}");
}

// T-WEB-01-1
#[test]
fn parse_upgrades_plain_http_and_bare_hosts() {
    for given in ["http://Example.org/a#x", "example.org/a"] {
        let p = parse(given).expect("upgraded");
        assert_eq!(p.url, "https://example.org/a", "{given}");
        assert_eq!(p.host, "example.org");
        assert_eq!(p.port.unwrap_or(443), 443);
        assert!(p.upgraded);
    }
}

// T-WEB-01-2
#[test]
fn parse_refuses_addresses_over_2048_bytes() {
    let long = format!("https://example.org/{}", "a".repeat(2029));
    assert_eq!(long.len(), 2049);
    assert_eq!(parse(&long).map_err(|e| e.code), Err("tool.input"));
    let fits = format!("https://example.org/{}", "a".repeat(2028));
    assert!(parse(&fits).is_ok());
}

// T-WEB-01-3
#[test]
fn parse_never_panics_and_is_idempotent() {
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let pieces = [
        "https://",
        "http://",
        "example.org",
        ":8443",
        "/a",
        "?q=1",
        "#f",
        "@",
        "%2e",
        "。",
        "[::1]",
        " ",
        "\\",
        "\u{0}",
    ];
    for round in 0..4000 {
        let mut bytes: Vec<u8> = Vec::new();
        let n = (next() % 4097) as usize;
        while bytes.len() < n {
            match next() % 3 {
                0 => bytes.push((next() % 256) as u8),
                _ => bytes.extend(pieces[(next() % pieces.len() as u64) as usize].as_bytes()),
            }
            if round % 2 == 0 && bytes.len() > 64 {
                break;
            }
        }
        bytes.truncate(n.max(1).min(bytes.len()));
        let text = String::from_utf8_lossy(&bytes);
        if let Ok(p) = parse(&text) {
            let again = parse(&p.url).expect("a normal form parses");
            assert_eq!(
                (&again.url, &again.host, again.port),
                (&p.url, &p.host, p.port)
            );
            assert!(!again.upgraded, "{text:?}");
        }
    }
}

// T-WEB-02-3
#[test]
fn public_v4_table_covers_special_ranges() {
    use harness_toolkit::web::address::public_v4;
    let given = [
        "100.64.0.1",
        "169.254.169.254",
        "198.18.0.1",
        "192.0.0.8",
        "224.0.0.1",
        "93.184.216.34",
    ];
    let got: Vec<bool> = given
        .iter()
        .map(|a| public_v4(v4(a).expect("an address")))
        .collect();
    assert_eq!(got, [false, false, false, false, false, true]);
}
