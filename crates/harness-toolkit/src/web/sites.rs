// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Site lists: the preset's `[web] allow` and `deny` and the person's own
//! refused sites, merged for one session. A pattern is a host name of at
//! least two labels: `example.org` covers that host and every name under
//! it, `*.example.org` only the names under it. Pure functions over text.

use harness_core::kits::sites::{ascii_site, check_sites};
pub use harness_core::kits::sites::{MAX_PATTERN, MAX_PATTERNS};

/// The site lists of one session: the preset's allow and deny lists and
/// the person's deny list, already merged.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SiteRules {
    allow: Vec<String>,
    deny: Vec<String>,
}

/// Check one list: `Err` names the first bad pattern. Kept in ASCII form,
/// as `parse` gives hosts.
fn checked(list: &[String], which: &str) -> Result<Vec<String>, String> {
    check_sites(list, which)?;
    Ok(list.iter().filter_map(|p| ascii_site(p)).collect())
}

impl SiteRules {
    /// Check and keep the lists. `Err` names the first bad pattern and why.
    pub fn new(allow: &[String], deny: &[String]) -> Result<Self, String> {
        Ok(Self {
            allow: checked(allow, "allow")?,
            deny: checked(deny, "deny")?,
        })
    }

    /// The same rules with more deny patterns (the person's list).
    pub fn with_denied(&self, deny: &[String]) -> Result<Self, String> {
        let more = checked(deny, "deny")?;
        let mut out = self.clone();
        for p in more {
            if !out.deny.contains(&p) {
                out.deny.push(p);
            }
        }
        Ok(out)
    }

    /// The same rules with every good pattern of the person's list added
    /// to the refused sites; a bad one is dropped and the rest kept.
    pub fn with_denied_lenient(&self, deny: &[String]) -> Self {
        let good: Vec<String> = deny
            .iter()
            .filter(|p| harness_core::kits::sites::is_site_pattern(p))
            .cloned()
            .collect();
        self.with_denied(&good).unwrap_or_else(|_| self.clone())
    }

    /// Whether `host` (lower case, as `parse` gives it) is refused: a deny
    /// pattern covers it, or an allow list is set and none of it does.
    pub fn refuses(&self, host: &str) -> bool {
        let covered = |list: &[String]| list.iter().any(|p| pattern_matches(p, host));
        covered(&self.deny) || (!self.allow.is_empty() && !covered(&self.allow))
    }

    /// Whether an allow list is set.
    pub fn narrowed(&self) -> bool {
        !self.allow.is_empty()
    }

    /// Whether any list is set.
    pub fn any(&self) -> bool {
        !self.allow.is_empty() || !self.deny.is_empty()
    }
}

/// Whether `pattern` covers `host`: `example.org` covers that host and
/// every name ending `.example.org`; `*.example.org` only the latter.
pub fn pattern_matches(pattern: &str, host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    match pattern.strip_prefix("*.") {
        Some(base) => host.len() > base.len() + 1 && host.ends_with(&format!(".{base}")),
        None => host == pattern || host.ends_with(&format!(".{pattern}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn bad_patterns_are_named() {
        for p in [
            "com",
            "https://a.example",
            "a.example/x",
            "a.example:80",
            "A.example",
            "a .example",
            "a.*.example",
            "*.com",
            "",
            "a@b.example",
        ] {
            let e = SiteRules::new(&list(&[p]), &[]).unwrap_err();
            assert!(e.starts_with("[web] allow: \""), "{p}: {e}");
            assert!(e.ends_with("\" is not a site name."), "{p}: {e}");
        }
        let e = SiteRules::new(&[], &list(&["com"])).unwrap_err();
        assert_eq!(e, "[web] deny: \"com\" is not a site name.");
        let many: Vec<String> = (0..=MAX_PATTERNS)
            .map(|i| format!("s{i}.example"))
            .collect();
        assert!(SiteRules::new(&many, &[]).is_err());
        assert!(SiteRules::new(&list(&["*.example.org", "example.org"]), &[]).is_ok());
    }

    #[test]
    fn deny_wins_and_an_allow_list_narrows() {
        let rules = SiteRules::new(&list(&["example.org"]), &list(&["bad.example.org"])).unwrap();
        assert!(!rules.refuses("example.org"));
        assert!(!rules.refuses("news.example.org"));
        assert!(rules.refuses("bad.example.org"));
        assert!(rules.refuses("x.bad.example.org"));
        assert!(rules.refuses("other.example"));
        assert!(rules.narrowed());
        let star = SiteRules::new(&list(&["*.example.org"]), &[]).unwrap();
        assert!(star.refuses("example.org"));
        assert!(!star.refuses("a.example.org"));
        let person = SiteRules::default().with_denied_lenient(&list(&["com", "x.example"]));
        assert!(person.refuses("x.example") && !person.refuses("com.example"));
    }

    #[test]
    fn a_name_with_other_letters_matches_its_ascii_form() {
        let rules = SiteRules::new(&[], &list(&["bücher.example"])).unwrap();
        assert!(rules.refuses("xn--bcher-kva.example"));
        assert!(rules.refuses("shop.xn--bcher-kva.example"));
        assert!(!rules.refuses("bcher.example"));
        let only = SiteRules::new(&list(&["*.bücher.example"]), &[]).unwrap();
        assert!(!only.refuses("a.xn--bcher-kva.example"));
        assert!(only.refuses("xn--bcher-kva.example"));
        // A letter whose form is not certain is refused, never guessed.
        assert!(SiteRules::new(&[], &list(&["straße.example"])).is_err());
        let lenient = SiteRules::default().with_denied_lenient(&list(&["straße.example"]));
        assert!(!lenient.any());
    }
}
