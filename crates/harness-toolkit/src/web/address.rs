// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Addresses, as text: reading one apart, and telling a public network
//! address from one that must never be reached (private, loopback,
//! link-local and the other special ranges), in every spelling. Pure
//! functions over text; nothing here looks a name up.
//!
//! The engine's egress applies its own rules when it connects. This is
//! what the tools refuse before they ask it, and what the fakes use, so
//! a fake refuses what the engine would.

use super::WebError;
use harness_core::kits::web_errors as code;

/// A secure address, read apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// The normal form, as it is fetched, shown and compared:
    /// `https://host[:port]/path[?query]`, scheme and host in lower case,
    /// no fragment, the port only when it is not 443.
    pub url: String,
    /// The host: a name, or an address literal (IPv6 in brackets).
    pub host: String,
    /// The port when it is not 443.
    pub port: Option<u16>,
    /// The input had no scheme or `http://` and was made `https://`.
    pub upgraded: bool,
}

const NOT_AN_ADDRESS: &str =
    "That is not a web address. Give a full address starting with https://.";

fn bad() -> WebError {
    WebError::new(code::FAILED, NOT_AN_ADDRESS)
}

/// The scheme of `url` in lower case and what follows it, or `None` for
/// text with no scheme: no `://`, and nothing like `name:` before the
/// first `/` but a host and a port (`example.org:8080`).
fn scheme(url: &str) -> Option<(String, &str)> {
    if let Some((s, rest)) = url.split_once("://") {
        if !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
        {
            return Some((s.to_ascii_lowercase(), rest));
        }
    }
    let letters = url.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (name, after) = url.split_at(letters);
    let after = after.strip_prefix(':')?;
    let port = after.split('/').next().unwrap_or("");
    if letters == 0 || (!port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    // A scheme without `//` is never a web address, whatever its name.
    Some((format!("{}:", name.to_ascii_lowercase()), after))
}

/// The scheme an address is written with, in lower case without `:`;
/// `None` when it has none.
pub fn scheme_of(url: &str) -> Option<String> {
    let (s, _) = scheme(url.trim())?;
    Some(s.trim_end_matches(':').to_owned())
}

/// Whether an address is a web one: `https`, `http` or no scheme.
pub fn is_web(url: &str) -> bool {
    scheme_of(url).is_none_or(|s| s == "https" || s == "http")
}

/// Read a web address apart, as the address rules of `docs/kits-web.md`
/// say. `http://` and an address with no scheme are made `https://`, and
/// say so; any other scheme is refused as insecure. More than
/// [`MAX_ADDRESS`](super::MAX_ADDRESS) bytes is `tool.input`; a user name,
/// a space, a control character, an empty label or host, and a bad port
/// are refused as not an address.
pub fn parse(url: &str) -> Result<Parsed, WebError> {
    let url = url.trim_matches(|c: char| c.is_ascii_whitespace());
    if url.is_empty() {
        return Err(WebError::new(
            "tool.input",
            "The address is empty. Give a full address starting with https://.",
        ));
    }
    if url.len() > super::MAX_ADDRESS {
        return Err(WebError::new(
            "tool.input",
            "The address is over 2,048 bytes. Give a shorter one.",
        ));
    }
    let (rest, upgraded) = match scheme(url) {
        Some((s, rest)) if s == "https" => (rest, false),
        Some((s, rest)) if s == "http" => (rest, true),
        Some((s, _)) => {
            let shown: String = s.chars().take(16).collect();
            return Err(WebError::new(
                code::INSECURE,
                format!("Only https addresses are read. {shown} is not."),
            ));
        }
        None => (url, true),
    };
    if url.is_empty()
        || url
            .chars()
            .any(|c| (c as u32) < 0x20 || c as u32 == 0x7f || c == ' ' || c == '\\')
    {
        return Err(bad());
    }
    if url.chars().any(char::is_whitespace) {
        return Err(bad());
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains('@') {
        return Err(WebError::new(
            code::FAILED,
            "An address with a user name is not read. Remove the part before @.",
        ));
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => {
            let (inside, after) = v6.split_once(']').ok_or_else(bad)?;
            // After the closing bracket comes a port or nothing: text
            // there is never dropped, the address is refused.
            let port = match after {
                "" => None,
                a => Some(a.strip_prefix(':').ok_or_else(bad)?),
            };
            (format!("[{inside}]"), port)
        }
        None => match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_owned(), Some(p)),
            None => (authority.to_owned(), None),
        },
    };
    // Brackets and colons belong only to a bracketed address literal.
    let inner = match host.strip_prefix('[') {
        Some(h) => h.strip_suffix(']').unwrap_or(h),
        None => host.as_str(),
    };
    if inner.contains(['[', ']']) || (inner.len() == host.len() && host.contains(':')) {
        return Err(bad());
    }
    let port = match port {
        None | Some("") => 443,
        Some(p) => Some(p)
            .filter(|p| p.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|p| *p != 0)
            .ok_or_else(bad)?,
    };
    // Full-width and ideographic dots are dots.
    let host: String = host
        .chars()
        .map(|c| match c {
            '\u{ff0e}' | '\u{3002}' | '\u{ff61}' => '.',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    let host = host.strip_suffix('.').unwrap_or(&host).to_owned();
    let plain = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-._[]:".contains(c));
    // One trailing dot is the root; any other empty label is no host.
    let empty_label = host.contains("..") || host.starts_with('.') || host.ends_with('.');
    let long = host.len() > 253 || host.split('.').any(|l| l.len() > 63);
    if host.is_empty() || host == "[]" || !plain || empty_label || long {
        return Err(bad());
    }
    let tail = tail.split('#').next().unwrap_or("");
    let path = match tail {
        "" => "/".to_owned(),
        t if t.starts_with('?') => format!("/{t}"),
        t => t.to_owned(),
    };
    let (shown_port, port) = match port {
        443 => (String::new(), None),
        p => (format!(":{p}"), Some(p)),
    };
    Ok(Parsed {
        url: format!("https://{host}{shown_port}{path}"),
        host,
        port,
        upgraded,
    })
}

/// One numeric part of an IPv4 spelling: decimal, `0x` hex or leading-zero
/// octal.
fn number(part: &str) -> Option<u64> {
    let (digits, radix) = match part {
        p if p.starts_with("0x") || p.starts_with("0X") => (&p[2..], 16),
        p if p.len() > 1 && p.starts_with('0') => (&p[1..], 8),
        p => (p, 10),
    };
    if digits.is_empty() {
        return (radix == 16).then_some(0);
    }
    if digits.len() > 16 {
        return None;
    }
    u64::from_str_radix(digits, radix).ok()
}

/// An IPv4 address in any numeric spelling: one to four parts, the last
/// filling the bytes that are left, as `2130706433`, `0x7f.1`, `0177.0.0.1`.
pub fn v4(text: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = text.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let numbers: Option<Vec<u64>> = parts.iter().map(|p| number(p)).collect();
    let numbers = numbers?;
    let (last, first) = numbers.split_last()?;
    let mut value: u64 = 0;
    for n in first {
        if *n > 255 {
            return None;
        }
        value = (value << 8) | n;
    }
    let room = 8 * (4 - first.len()) as u32;
    if *last >= 1u64 << room {
        return None;
    }
    let value = ((value << room) | last) as u32;
    Some(value.to_be_bytes())
}

/// An IPv6 address, without brackets and without a zone: full or with one
/// `::`, with or without a dotted IPv4 tail.
pub fn v6(text: &str) -> Option<[u8; 16]> {
    if text.contains('%') || text.is_empty() {
        return None;
    }
    let groups = |side: &str| -> Option<Vec<u16>> {
        if side.is_empty() {
            return Some(Vec::new());
        }
        let parts: Vec<&str> = side.split(':').collect();
        let mut out = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            if p.contains('.') {
                // A dotted tail, in the plain four-part decimal spelling.
                let plain = p.split('.').count() == 4
                    && p.split('.').all(|d| {
                        !d.is_empty() && d.len() <= 3 && d.bytes().all(|b| b.is_ascii_digit())
                    });
                if i + 1 != parts.len() || !plain {
                    return None;
                }
                let b: Vec<u16> = p
                    .split('.')
                    .map(|d| d.parse::<u16>().ok().filter(|n| *n <= 255))
                    .collect::<Option<_>>()?;
                out.push((b[0] << 8) | b[1]);
                out.push((b[2] << 8) | b[3]);
            } else {
                if p.is_empty() || p.len() > 4 {
                    return None;
                }
                out.push(u16::from_str_radix(p, 16).ok()?);
            }
        }
        Some(out)
    };
    let all: Vec<u16> = match text.split_once("::") {
        Some((head, tail)) => {
            if tail.contains("::") {
                return None;
            }
            let (h, t) = (groups(head)?, groups(tail)?);
            if h.len() + t.len() > 7 {
                return None;
            }
            let zeros = vec![0u16; 8 - h.len() - t.len()];
            [h, zeros, t].concat()
        }
        None => groups(text)?,
    };
    if all.len() != 8 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, g) in all.iter().enumerate() {
        out[2 * i..2 * i + 2].copy_from_slice(&g.to_be_bytes());
    }
    Some(out)
}

/// Whether an IPv4 address is one a fetch may reach: not "this network",
/// private, shared, loopback, link-local, a protocol or documentation
/// range, the retired relay range, a benchmark range, multicast,
/// reserved or broadcast.
pub fn public_v4(a: [u8; 4]) -> bool {
    let blocked = match a {
        [0, ..] | [10, ..] | [127, ..] => true,
        [100, b, ..] if (64..128).contains(&b) => true,
        [169, 254, ..] => true,
        [172, b, ..] if (16..32).contains(&b) => true,
        [192, 0, 0, _] | [192, 0, 2, _] | [192, 88, 99, _] | [192, 168, ..] => true,
        [198, 18 | 19, ..] | [198, 51, 100, _] | [203, 0, 113, _] => true,
        [first, ..] if first >= 224 => true,
        _ => false,
    };
    !blocked
}

/// Whether an IPv6 address is one a fetch may reach. An address that
/// carries an IPv4 one (mapped, compatible, translated, 6to4) is judged
/// by the address it carries; tunnelled, unique-local, link-local,
/// site-local, multicast, documentation and unspecified ranges are not
/// public.
pub fn public_v6(a: [u8; 16]) -> bool {
    let four = |i: usize| [a[i], a[i + 1], a[i + 2], a[i + 3]];
    let zeros = |n: usize| a[..n].iter().all(|b| *b == 0);
    if zeros(12) {
        // Unspecified, loopback, and the IPv4-compatible form.
        return a[12..] != [0, 0, 0, 0] && a[12..] != [0, 0, 0, 1] && public_v4(four(12));
    }
    if zeros(10) && a[10] == 0xff && a[11] == 0xff {
        return public_v4(four(12));
    }
    // Translated: 64:ff9b::/96 and the local-use 64:ff9b:1::/48.
    if a[..4] == [0, 0x64, 0xff, 0x9b] {
        return a[4..12].iter().all(|b| *b == 0) && public_v4(four(12));
    }
    if a[..2] == [0x20, 0x02] {
        return public_v4(four(2));
    }
    let blocked = (a[0] == 0x20 && a[1] == 0x01 && a[2] == 0 && a[3] == 0)
        || (a[0] == 0x20 && a[1] == 0x01 && a[2] == 0x0d && a[3] == 0xb8)
        // Documentation, 3fff::/20, and benchmarking, 2001:2::/48.
        || (a[0] == 0x3f && a[1] == 0xff && a[2] & 0xf0 == 0)
        || a[..6] == [0x20, 0x01, 0, 0x02, 0, 0]
        || a[0] & 0xfe == 0xfc
        || (a[0] == 0xfe && a[1] & 0x80 == 0x80)
        || a[0] == 0xff
        // Only global unicast, 2000::/3, is public.
        || a[0] & 0xe0 != 0x20;
    !blocked
}

/// What a host is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKind {
    /// A name to look up.
    Name,
    /// An address literal a fetch may reach.
    Public,
    /// An address literal, or a name, that is never reached: private,
    /// loopback, link-local, a local name, or a number that is no address.
    Blocked,
}

/// Classify a host as [`parse`] gives it, or a name answer (an address
/// without brackets). A host whose last label is a number is an address
/// or nothing: `127.1`, `0x7f000001` and `017700000001` are loopback.
pub fn classify(host: &str) -> HostKind {
    let of = |public: bool| {
        if public {
            HostKind::Public
        } else {
            HostKind::Blocked
        }
    };
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    if let Some(inside) = host.strip_prefix('[') {
        let inside = inside.strip_suffix(']').unwrap_or(inside);
        return of(v6(inside).is_some_and(public_v6));
    }
    if host.contains(':') {
        return of(v6(&host).is_some_and(public_v6));
    }
    let last = host.rsplit('.').next().unwrap_or("");
    let numeric = !last.is_empty()
        && (last.bytes().all(|b| b.is_ascii_digit())
            || (last.starts_with("0x") && last[2..].bytes().all(|b| b.is_ascii_hexdigit())));
    if numeric {
        return of(v4(&host).is_some_and(public_v4));
    }
    let local = ["localhost", "local", "internal", "lan", "home", "intranet"];
    let single = !host.contains('.');
    if single || local.contains(&last) || host.ends_with(".home.arpa") || host.is_empty() {
        return HostKind::Blocked;
    }
    HostKind::Name
}

/// The last two labels of a name, or the whole host for an address: what
/// the fakes use as a site's registered name. The engine works it out
/// from the public suffix list.
pub fn last_two_labels(host: &str) -> String {
    if classify(host) != HostKind::Name {
        return host.to_owned();
    }
    let labels: Vec<&str> = host.split('.').collect();
    labels[labels.len().saturating_sub(2)..].join(".")
}

/// Every web address in a piece of text, written with `https://` or
/// `http://`, in the normal form [`parse`] gives, with the punctuation a
/// sentence puts after one left off.
pub fn addresses_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    let next = |from: usize| {
        let at = |p: &str| lower[from..].find(p);
        match (at("https://"), at("http://")) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    };
    while let Some(i) = next(from) {
        let start = from + i;
        let rest = &text[start..];
        let end = rest
            .find(|c: char| c.is_whitespace() || c.is_control() || "<>\"'`|\\^{}".contains(c))
            .unwrap_or(rest.len());
        let mut found = &rest[..end];
        loop {
            let cut = found.trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_']);
            let cut = match cut.chars().last() {
                Some(')') if !cut.contains('(') => &cut[..cut.len() - 1],
                Some(']') if !cut.contains('[') => &cut[..cut.len() - 1],
                _ => cut,
            };
            if cut.len() == found.len() {
                break;
            }
            found = cut;
        }
        if let Ok(p) = parse(found) {
            if !out.contains(&p.url) {
                out.push(p.url);
            }
        }
        from = start + end.max("https://".len());
    }
    out
}
