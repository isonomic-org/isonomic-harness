// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a kit call touches, and what may cover it: scopes, the access a
//! tool's service resolves before policy judges the call, and the answers
//! of a grant check (`docs/kits.md`). Pure types.

use crate::kinds::{Effect, Remember, ScopeKind};
use serde::{Deserialize, Serialize};

/// What a call touches: a kind, an id and a label for the person, such as
/// folder "Design" or site "example.org".
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Scope {
    /// Folder, web, site, skills, sound or typing.
    pub kind: ScopeKind,
    /// Which one: the linked folder's id, `pages` or `search`, the site's
    /// registered name; `mic` or `system` for sound; `cursor` for typing.
    pub id: String,
    /// What the person sees.
    pub label: String,
}

/// One labelled value of an approval's preview: the real path, the size
/// change, the full command. Never cut short.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewItem {
    /// What it is.
    pub label: String,
    /// Its value, whole.
    pub value: String,
}

impl PreviewItem {
    /// A labelled value.
    pub fn new(label: &str, value: &str) -> Self {
        PreviewItem {
            label: label.to_owned(),
            value: value.to_owned(),
        }
    }

    /// A warning for the person: label `Warning`. Listed after the
    /// owner's items.
    pub fn warning(text: &str) -> Self {
        Self::new("Warning", text)
    }

    /// A value that came from outside (a title, a name, a site): hidden
    /// characters are shown as escapes. The second item, when present, is
    /// the warning that the text held hidden characters.
    pub fn outside(label: &str, value: &str) -> (Self, Option<Self>) {
        let (value, changed) = crate::safe::escape_hidden(value);
        let warning = changed.then(|| Self::warning("This text held hidden characters."));
        (Self::new(label, &value), warning)
    }
}

/// What a kit call will touch, resolved by the tool's service before policy
/// judges it. The run uses what resolving opened; it never looks a name up
/// a second time. Not part of the event schema: what the person needs from
/// it travels in the approval fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    /// What the call touches.
    pub scope: Scope,
    /// Labelled values for the approval.
    pub preview: Vec<PreviewItem>,
    /// Whether the engine can undo it.
    pub reversible: bool,
    /// The longest the person may be offered.
    pub remember: Remember,
    /// Whether the backend enforces the grants mechanically (a Cell).
    pub confined: bool,
    /// The effects the call can really have; `None` means the tool's own.
    /// Honoured only when confined, and only to drop effects.
    pub effects: Option<Vec<Effect>>,
    /// Other scopes of the same kind, any one of which covers the call as
    /// well as `scope` does (listing the linked folders needs a grant on
    /// one of them). The host checks `scope`, then these, and judges the
    /// call on the first that a grant covers. A tool fills it only when a
    /// grant on any one of these scopes covers everything the call
    /// touches. Usually empty.
    pub also: Vec<Scope>,
    /// Effects this one call has beside the tool's declared ones (a page
    /// on a site the person signed in to also reads private data). Always
    /// honoured, confined or not.
    pub adds: Vec<Effect>,
    /// The target usually holds secrets (a key file, an environment file).
    /// Policy asks every time, whatever grant is held.
    pub sensitive: bool,
}

impl Access {
    /// The effects a call to a tool with `declared` effects is judged on:
    /// the access's, when it is confined and reports any, kept only where
    /// the tool declares them; then every effect of `adds` not yet in the
    /// list, in the order of `adds`.
    pub fn narrow(access: Option<&Access>, declared: &[Effect]) -> Vec<Effect> {
        let mut effects = Self::narrowed(access, declared);
        for e in access.map_or(&[][..], |a| &a.adds) {
            if !effects.contains(e) {
                effects.push(e.clone());
            }
        }
        effects
    }

    fn narrowed(access: Option<&Access>, declared: &[Effect]) -> Vec<Effect> {
        match access {
            Some(Access {
                confined: true,
                effects: Some(reported),
                ..
            }) => declared
                .iter()
                .filter(|e| reported.contains(e))
                .cloned()
                .collect(),
            _ => declared.to_vec(),
        }
    }
}

/// A rule that forbids a tool on what matches a pattern. The host's, the
/// preset's and the person's rules are read in that order; the first hit
/// refuses the call before any grant or approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DenyRule {
    /// The tool's name, or `*` for every tool.
    pub tool: String,
    /// `*` matches any run of characters, `?` one; case is ignored.
    pub pattern: String,
}

impl DenyRule {
    /// A rule.
    pub fn new(tool: &str, pattern: &str) -> Self {
        DenyRule {
            tool: tool.to_owned(),
            pattern: pattern.to_owned(),
        }
    }
}

/// The limits of a rule list. Every place that stores rules (the preset,
/// the engine's settings) checks them; the toolkit's fake does too.
pub mod deny_limits {
    use super::DenyRule;
    use crate::safe::first_hidden;

    /// The most rules one app may have.
    pub const RULES_MAX: usize = 64;
    /// The longest pattern, in characters.
    pub const PATTERN_MAX: usize = 200;
    /// The longest tool name a rule may give, in characters.
    const TOOL_MAX: usize = 64;

    /// Whether a rule list is within the limits; the error is one sentence.
    pub fn validate(rules: &[DenyRule]) -> Result<(), String> {
        if rules.len() > RULES_MAX {
            return Err(format!("too many deny rules (the limit is {RULES_MAX})"));
        }
        let tool_char =
            |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'*';
        for r in rules {
            let tool_ok =
                (1..=TOOL_MAX).contains(&r.tool.chars().count()) && r.tool.bytes().all(tool_char);
            if !tool_ok {
                return Err("a deny rule names no tool".into());
            }
            let len = r.pattern.chars().count();
            if !(1..=PATTERN_MAX).contains(&len) || first_hidden(&r.pattern).is_some() {
                return Err(format!(
                    "a deny pattern must have 1 to {PATTERN_MAX} characters"
                ));
            }
        }
        Ok(())
    }
}

/// What a call is about, for deny rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subjects {
    /// Each thing the call touches: a path, an address, a site, an app,
    /// or one separate command.
    Listed(Vec<String>),
    /// The input could not be read to the end.
    Unreadable,
}

/// A grant check's answer for one effect on one scope: the same three
/// answers the identity check gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantAnswer {
    /// A grant covers it without asking.
    Allow,
    /// A grant covers it, marked "ask first".
    Ask,
    /// Nothing covers it; the reason is readable.
    Deny(String),
}

/// One grant a session can use, as `held` lists it: an effect on a scope.
/// Feeds the offer rule and the context line.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HeldGrant {
    /// The act it allows: read, write, fetch, act or execute, as an effect.
    pub effect: Effect,
    /// What it covers.
    pub scope: Scope,
    /// Marked "ask first".
    pub ask_first: bool,
}

/// The act a tool's grant check is made for, as an effect: read or write
/// for a folder tool (execute for a command), fetch for the web, act for a
/// site, write for skills, read for sound, write for typing, read for the
/// screen, act for another app, and write or read for a store (by whether
/// the tool changes data). `None` for a tool with no scope.
pub fn grant_effect(scope: Option<&ScopeKind>, effects: &[Effect]) -> Option<Effect> {
    let has = |e: Effect| effects.contains(&e);
    Some(match scope? {
        ScopeKind::Folder if has(Effect::ExecutesCode) => Effect::ExecutesCode,
        ScopeKind::Folder if has(Effect::ModifiesData) => Effect::ModifiesData,
        ScopeKind::Folder => Effect::ReadsPrivateData,
        ScopeKind::Web => Effect::IngestsUntrustedContent,
        ScopeKind::Site => Effect::ActsOutward,
        ScopeKind::Skills => Effect::ModifiesData,
        ScopeKind::Audio => Effect::ReadsPrivateData,
        ScopeKind::Typing => Effect::ModifiesData,
        ScopeKind::Screen => Effect::ReadsPrivateData,
        ScopeKind::App => Effect::ActsOutward,
        ScopeKind::Store if has(Effect::ModifiesData) => Effect::ModifiesData,
        ScopeKind::Store => Effect::ReadsPrivateData,
        ScopeKind::Memory => Effect::ReadsPrivateData,
        // The session itself needs no grant.
        ScopeKind::Session | ScopeKind::Other(_) => return None,
    })
}

/// Whether a call with these effects on this scope kind only reads: its
/// effects are within reads-private and ingests-untrusted, or add
/// acts-outward on scope kind `Web` (fetching an address). An effect this
/// build does not know (`Effect::Other`) is not a read.
pub fn reads_only(scope: Option<&ScopeKind>, effects: &[Effect]) -> bool {
    effects.iter().all(|e| match e {
        Effect::ReadsPrivateData | Effect::IngestsUntrustedContent => true,
        Effect::ActsOutward => scope == Some(&ScopeKind::Web),
        _ => false,
    })
}

impl Remember {
    /// Its length: once 0, session 1, always 2. A value from a newer
    /// revision counts as once.
    pub fn rank(&self) -> u8 {
        match self {
            Remember::Session => 1,
            Remember::Always => 2,
            _ => 0,
        }
    }

    /// The shorter of two.
    pub fn at_most(self, limit: &Remember) -> Remember {
        let rank = self.rank().min(limit.rank());
        [Remember::Once, Remember::Session, Remember::Always][rank as usize].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Effect; 5] = [
        Effect::ReadsPrivateData,
        Effect::IngestsUntrustedContent,
        Effect::ActsOutward,
        Effect::ExecutesCode,
        Effect::ModifiesData,
    ];

    fn subset(mask: u32) -> Vec<Effect> {
        (0..5)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| ALL[i].clone())
            .collect()
    }

    /// Invariant 12: narrowed effects are a subset of the tool's, and are
    /// narrowed only when the access is confined.
    #[test]
    fn an_access_only_narrows_and_only_when_confined() {
        let scope = Scope {
            kind: ScopeKind::Folder,
            id: "f".into(),
            label: "F".into(),
        };
        for declared in 0..32 {
            for reported in 0..32 {
                for confined in [false, true] {
                    let a = Access {
                        sensitive: false,
                        scope: scope.clone(),
                        preview: vec![],
                        reversible: true,
                        remember: Remember::Session,
                        confined,
                        effects: Some(subset(reported)),
                        also: Vec::new(),
                        adds: Vec::new(),
                    };
                    let tool = subset(declared);
                    let got = Access::narrow(Some(&a), &tool);
                    assert!(got.iter().all(|e| tool.contains(e)));
                    if !confined {
                        assert_eq!(got, tool);
                    }
                }
            }
            assert_eq!(Access::narrow(None, &subset(declared)), subset(declared));
        }
    }

    /// What an access adds is judged too, confined or not, after the
    /// declared effects and only once.
    #[test]
    fn an_access_adds_its_effects_after_the_declared_ones() {
        use Effect::*;
        for confined in [false, true] {
            let a = Access {
                sensitive: false,
                scope: Scope {
                    kind: ScopeKind::Web,
                    id: "pages".into(),
                    label: "Web pages".into(),
                },
                preview: vec![],
                reversible: false,
                remember: Remember::Once,
                confined,
                effects: confined.then(|| vec![IngestsUntrustedContent]),
                also: Vec::new(),
                adds: vec![ReadsPrivateData, IngestsUntrustedContent, ReadsPrivateData],
            };
            let got = Access::narrow(Some(&a), &[IngestsUntrustedContent, ActsOutward]);
            let want = match confined {
                true => vec![IngestsUntrustedContent, ReadsPrivateData],
                false => vec![IngestsUntrustedContent, ActsOutward, ReadsPrivateData],
            };
            assert_eq!(got, want);
        }
    }

    #[test]
    fn the_act_follows_the_scope() {
        use Effect::*;
        let f = Some(&ScopeKind::Folder);
        assert_eq!(
            grant_effect(f, &[ReadsPrivateData, IngestsUntrustedContent]),
            Some(ReadsPrivateData)
        );
        assert_eq!(grant_effect(f, &[ModifiesData]), Some(ModifiesData));
        assert_eq!(
            grant_effect(f, &[ExecutesCode, ActsOutward]),
            Some(ExecutesCode)
        );
        assert_eq!(
            grant_effect(Some(&ScopeKind::Web), &[ActsOutward]),
            Some(IngestsUntrustedContent)
        );
        assert_eq!(grant_effect(Some(&ScopeKind::Site), &[]), Some(ActsOutward));
        assert_eq!(
            grant_effect(Some(&ScopeKind::Audio), &[]),
            Some(ReadsPrivateData)
        );
        assert_eq!(
            grant_effect(Some(&ScopeKind::Typing), &[]),
            Some(ModifiesData)
        );
        assert_eq!(grant_effect(None, &[ModifiesData]), None);
        assert_eq!(grant_effect(Some(&ScopeKind::Other("x".into())), &[]), None);
    }

    // T-PRM-04-1
    #[test]
    fn grant_effect_rows_for_the_sense_kinds() {
        use Effect::*;
        let rows = [
            (ScopeKind::Screen, ReadsPrivateData),
            (ScopeKind::App, ActsOutward),
            (ScopeKind::Audio, ReadsPrivateData),
            (ScopeKind::Typing, ModifiesData),
        ];
        for mask in 0..32 {
            for (kind, act) in &rows {
                assert_eq!(grant_effect(Some(kind), &subset(mask)), Some(act.clone()));
            }
        }
        let store = Some(&ScopeKind::Store);
        assert_eq!(grant_effect(store, &[ModifiesData]), Some(ModifiesData));
        assert_eq!(
            grant_effect(store, &[ReadsPrivateData]),
            Some(ReadsPrivateData)
        );
    }

    #[test]
    fn remember_never_grows() {
        let all = [
            Remember::Once,
            Remember::Session,
            Remember::Always,
            Remember::Other("x".into()),
        ];
        for a in &all {
            for b in &all {
                let got = a.clone().at_most(b);
                assert!(got.rank() <= a.rank().min(b.rank()));
                assert!(!matches!(got, Remember::Other(_)));
            }
        }
    }
}
