// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A helper never does what its parent may not: its preset is the
//! built-in helper preset cut by the parent's. Deny rules and refused
//! sites are joined, the allowed sites are the parent's (or what both
//! allow), autonomy is the stricter and the pre-approved outward tools
//! are only those both pre-approve.

use harness_preset::{Preset, WebTable};

/// `child` cut by `parent`: never looser than either.
pub(super) fn narrowed(child: &Preset, parent: &Preset) -> Preset {
    let mut p = child.clone();
    let (mine, theirs) = (&mut p.policy, &parent.policy);
    joined(&mut mine.deny, &theirs.deny);
    let policy = &mut mine.policy;
    policy.autonomy = policy.autonomy.stricter(theirs.policy.autonomy);
    let outward = &theirs.policy.allow_outward;
    policy.allow_outward.retain(|t| outward.contains(t));
    p.web = sites(&child.web, &parent.web);
    p
}

/// The site lists of both: every refused site, and only sites both allow.
fn sites(child: &WebTable, parent: &WebTable) -> WebTable {
    let mut deny = child.deny.clone();
    joined(&mut deny, &parent.deny);
    let both: Vec<String> = (child.allow.iter())
        .filter(|s| parent.allow.contains(s))
        .cloned()
        .collect();
    // An empty list allows any site, so an empty overlap keeps the
    // parent's list rather than widening it.
    let allow = match (child.allow.is_empty(), parent.allow.is_empty()) {
        (_, true) => child.allow.clone(),
        (true, false) => parent.allow.clone(),
        (false, false) if both.is_empty() => parent.allow.clone(),
        (false, false) => both,
    };
    WebTable { allow, deny }
}

/// Add to `into` what `more` has and it lacks.
fn joined<T: Clone + PartialEq>(into: &mut Vec<T>, more: &[T]) {
    for x in more {
        if !into.contains(x) {
            into.push(x.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(allow: &[&str], deny: &[&str]) -> WebTable {
        let own = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect();
        WebTable {
            allow: own(allow),
            deny: own(deny),
        }
    }

    #[test]
    fn a_helper_goes_to_no_site_its_parent_may_not() {
        let got = sites(
            &table(&[], &["a.example"]),
            &table(&["b.example"], &["c.example"]),
        );
        assert_eq!(got, table(&["b.example"], &["a.example", "c.example"]));
        let got = sites(
            &table(&["b.example", "d.example"], &[]),
            &table(&["b.example"], &[]),
        );
        assert_eq!(got, table(&["b.example"], &[]));
        // No overlap keeps the parent's list: an empty one would allow any.
        let got = sites(&table(&["d.example"], &[]), &table(&["b.example"], &[]));
        assert_eq!(got, table(&["b.example"], &[]));
        let got = sites(&table(&["d.example"], &[]), &table(&[], &[]));
        assert_eq!(got, table(&["d.example"], &[]));
    }
}
