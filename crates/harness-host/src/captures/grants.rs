// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The app's grants a capture needs. A grant stands while it is granted
//! and was not revoked since the capture started: one revoked and issued
//! again ends the capture all the same. Screen watches and sound
//! captures count revokes the same way.

use super::lock;
use crate::host::{Inner, Slot};
use harness_core::access;
use harness_core::capture::{CaptureKind, CaptureSource};
use harness_core::*;
use harness_loop::CaptureInfo;
use harness_policy::capture::needs;

/// How often each scope a capture needs had been revoked when it started.
pub(crate) type Counted = Vec<(ScopeKind, &'static str, u64)>;

/// The app's own permission for each of `scopes` stands, without asking.
pub(crate) fn granted(inner: &Inner, slot: &Slot, kind: &ScopeKind, id: &str) -> bool {
    let Some(grants) = &inner.deps.grants else {
        return false;
    };
    let Some(effect) = access::grant_effect(Some(kind), &[]) else {
        return false;
    };
    grants.check(&slot.app, &slot.id, &effect, &scope_of(kind, id)) == access::GrantAnswer::Allow
}

/// How often the app's grant on the scope was revoked, as the engine
/// counts; 0 with no grants.
pub(crate) fn revokes(inner: &Inner, slot: &Slot, kind: &ScopeKind, id: &str) -> u64 {
    let grants = inner.deps.grants.as_ref();
    grants.map_or(0, |g| g.revoked(&slot.app, &scope_of(kind, id)))
}

/// The grant is granted and was not revoked since it had been `since`
/// times.
pub(crate) fn stands(inner: &Inner, slot: &Slot, kind: &ScopeKind, id: &str, since: u64) -> bool {
    revokes(inner, slot, kind, id) == since && granted(inner, slot, kind, id)
}

/// The revokes of every scope a capture of `kind` and `sources` needs,
/// read before its grants are.
pub(crate) fn count(
    inner: &Inner,
    slot: &Slot,
    kind: &CaptureKind,
    sources: &[CaptureSource],
) -> Counted {
    let count = |(scope, id): (ScopeKind, &'static str)| {
        let n = revokes(inner, slot, &scope, id);
        (scope, id, n)
    };
    let delivers = delivers(kind, &slot.cfg.preset.capture);
    needs(sources, delivers).map(count).collect()
}

/// Whether a capture of `kind` types its text, by the preset: then it
/// needs the typing grant.
pub(crate) fn delivers(kind: &CaptureKind, settings: &harness_preset::CaptureSettings) -> bool {
    *kind == CaptureKind::Dictation && settings.deliver == harness_preset::Delivery::Insert
}

fn scope_of(kind: &ScopeKind, id: &str) -> access::Scope {
    access::Scope {
        kind: kind.clone(),
        id: id.into(),
        label: id.into(),
    }
}

impl Inner {
    /// The grants of a capture still stand, as counted at its start.
    pub(crate) fn may_go_on(&self, slot: &Slot, c: &CaptureInfo) -> bool {
        let screen = c.kind != CaptureKind::ScreenWatch || self.watch_stands(slot);
        let key = (slot.id.clone(), c.capture.clone());
        let counted = self
            .senses
            .as_ref()
            .and_then(|s| lock(&s.counted).get(&key).cloned());
        let since = |kind: &ScopeKind, id: &str| {
            let at = counted
                .as_ref()?
                .iter()
                .find(|(k, i, _)| k == kind && *i == id);
            at.map(|(_, _, n)| *n)
        };
        screen
            && needs(&c.sources, delivers(&c.kind, &slot.cfg.preset.capture)).all(|(kind, id)| {
                match since(&kind, id) {
                    Some(n) => stands(self, slot, &kind, id, n),
                    None => granted(self, slot, &kind, id),
                }
            })
    }

    /// Forget the counts of the session's captures that are done.
    pub(crate) fn forget_counts(&self, slot: &Slot, open: &[CaptureInfo]) {
        let Some(senses) = &self.senses else { return };
        let gone = |(s, c): &(SessionId, CaptureId)| {
            *s == slot.id && !open.iter().any(|o| o.capture == *c)
        };
        lock(&senses.counted).retain(|key, _| !gone(key));
        lock(&senses.aims).retain(|key, _| !gone(key));
    }
}
