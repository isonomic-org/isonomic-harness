// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Site patterns, as the `[web]` table of a preset and the person's own
//! refused sites write them: a host name of at least two labels, lower
//! case, with an optional leading `*.`. The check is shared by the preset
//! loader and the web kit. A name with letters outside a to z is kept in
//! its ASCII form, as hosts are compared. Pure functions over text.

use super::punycode::{certain, encode};

/// The most patterns in one list.
pub const MAX_PATTERNS: usize = 256;
/// The longest pattern, in bytes.
pub const MAX_PATTERN: usize = 253;

/// The ASCII form of a site pattern, as a URL's host is written: a label
/// that holds other letters becomes `xn--` and its punycode. `None` when
/// `pattern` is no site name, or holds a letter whose ASCII form is not
/// certain (upper case, one the name mapping changes, a mark).
pub fn ascii_site(pattern: &str) -> Option<String> {
    let bad = pattern.is_empty()
        || pattern.len() > MAX_PATTERN
        || pattern.contains(['/', ':', '?', '@'])
        || pattern
            .chars()
            .any(|c| c.is_whitespace() || c.is_uppercase());
    if bad {
        return None;
    }
    let (star, name) = match pattern.strip_prefix("*.") {
        Some(name) => ("*.", name),
        None => ("", pattern),
    };
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let mut labels = Vec::new();
    for label in name.split('.') {
        if label.is_empty() || !label.chars().all(|c| plain(c) || certain(c)) {
            return None;
        }
        labels.push(match label.is_ascii() {
            true => label.to_owned(),
            false => format!("xn--{}", encode(label)?),
        });
    }
    let out = format!("{star}{}", labels.join("."));
    (labels.len() >= 2 && out.len() <= MAX_PATTERN).then_some(out)
}

/// Whether `pattern` is a site name.
pub fn is_site_pattern(pattern: &str) -> bool {
    ascii_site(pattern).is_some()
}

/// Check one list, `which` being `allow` or `deny`: `Err` names the first
/// bad pattern, as `[web] allow: "com" is not a site name.`
pub fn check_sites(list: &[String], which: &str) -> Result<(), String> {
    if list.len() > MAX_PATTERNS {
        return Err(format!(
            "[web] {which}: more than {MAX_PATTERNS} sites are listed."
        ));
    }
    match list.iter().find(|p| !is_site_pattern(p)) {
        Some(p) => {
            let shown: String = p.chars().take(80).collect();
            let hint = match p.is_ascii() {
                true => "",
                false => "; write a name with letters outside a to z in its xn-- form",
            };
            Err(format!(
                "[web] {which}: \"{shown}\" is not a site name{hint}."
            ))
        }
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_are_host_names_of_two_labels() {
        for ok in ["example.org", "*.example.org", "a-b.example.co"] {
            assert!(is_site_pattern(ok), "{ok}");
        }
        for bad in [
            "com",
            "*.com",
            "Example.org",
            "https://x.org",
            "x.org/a",
            "a*.x.org",
            "",
            "a b.org",
        ] {
            assert!(!is_site_pattern(bad), "{bad}");
        }
        assert_eq!(
            ascii_site("*.bücher.example").as_deref(),
            Some("*.xn--bcher-kva.example")
        );
        assert_eq!(
            ascii_site("xn--bcher-kva.example").as_deref(),
            Some("xn--bcher-kva.example")
        );
        for unsure in [
            "straße.example",
            "ﬁle.example",
            "bu\u{308}cher.example",
            "BÜCHER.example",
        ] {
            assert_eq!(ascii_site(unsure), None, "{unsure}");
        }
        let e = check_sites(&["straße.example".to_owned()], "deny");
        assert_eq!(
            e,
            Err("[web] deny: \"straße.example\" is not a site name; write a name with letters outside a to z in its xn-- form.".to_owned())
        );
        let e = check_sites(&["com".to_owned()], "allow");
        assert_eq!(
            e,
            Err("[web] allow: \"com\" is not a site name.".to_owned())
        );
    }
}
