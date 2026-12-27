// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Site lists: the preset's `[web] allow` and `deny` and the person's own
//! refused sites, merged for one session. A pattern is a host name of at
//! least two labels: `example.org` covers that host and every name under
//! it, `*.example.org` only the names under it. Pure functions over text.

/// The most patterns in one list.
pub const MAX_PATTERNS: usize = 256;
/// The longest pattern, in bytes.
pub const MAX_PATTERN: usize = 253;

/// The site lists of one session: the preset's allow and deny lists and
/// the person's deny list, already merged.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SiteRules {
    allow: Vec<String>,
    deny: Vec<String>,
}

/// Why `pattern` is not a site name, or `None` when it is one.
fn refused(pattern: &str) -> Option<()> {
    let bad = pattern.is_empty()
        || pattern.len() > MAX_PATTERN
        || pattern.contains(['/', ':', '?', '@'])
        || pattern
            .chars()
            .any(|c| c.is_whitespace() || c.is_uppercase());
    if bad {
        return Some(());
    }
    let name = pattern.strip_prefix("*.").unwrap_or(pattern);
    let labels: Vec<&str> = name.split('.').collect();
    let plain = |l: &&str| {
        !l.is_empty()
            && l.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || !c.is_ascii())
    };
    (name.contains('*') || labels.len() < 2 || !labels.iter().all(plain)).then_some(())
}

/// Check one list: `Err` names the first bad pattern, as
/// `[web] allow: "com" is not a site name.`
fn checked(list: &[String], which: &str) -> Result<Vec<String>, String> {
    if list.len() > MAX_PATTERNS {
        return Err(format!(
            "[web] {which}: more than {MAX_PATTERNS} sites are listed."
        ));
    }
    for p in list {
        if refused(p).is_some() {
            let shown: String = p.chars().take(80).collect();
            return Err(format!("[web] {which}: \"{shown}\" is not a site name."));
        }
    }
    Ok(list.to_vec())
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
            .filter(|p| refused(p).is_none())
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
}
