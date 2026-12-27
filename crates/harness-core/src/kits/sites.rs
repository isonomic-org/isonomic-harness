// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Site patterns, as the `[web]` table of a preset and the person's own
//! refused sites write them: a host name of at least two labels, lower
//! case, with an optional leading `*.`. The check is shared by the preset
//! loader and the web kit. Pure functions over text.

/// The most patterns in one list.
pub const MAX_PATTERNS: usize = 256;
/// The longest pattern, in bytes.
pub const MAX_PATTERN: usize = 253;

/// Whether `pattern` is a site name.
pub fn is_site_pattern(pattern: &str) -> bool {
    let bad = pattern.is_empty()
        || pattern.len() > MAX_PATTERN
        || pattern.contains(['/', ':', '?', '@'])
        || pattern
            .chars()
            .any(|c| c.is_whitespace() || c.is_uppercase());
    if bad {
        return false;
    }
    let name = pattern.strip_prefix("*.").unwrap_or(pattern);
    let labels: Vec<&str> = name.split('.').collect();
    let plain = |l: &&str| {
        !l.is_empty()
            && l.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || !c.is_ascii())
    };
    !name.contains('*') && labels.len() >= 2 && labels.iter().all(plain)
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
            Err(format!("[web] {which}: \"{shown}\" is not a site name."))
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
        let e = check_sites(&["com".to_owned()], "allow");
        assert_eq!(
            e,
            Err("[web] allow: \"com\" is not a site name.".to_owned())
        );
    }
}
