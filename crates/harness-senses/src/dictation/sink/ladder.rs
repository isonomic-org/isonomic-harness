// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The method ladder and the refusals: pure, so the helper and the fake
//! follow the same rules.

use harness_core::capture::InsertMethod;
use harness_core::senses::errors;
use harness_core::Millis;
use std::collections::BTreeMap;

/// What one method attempt did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// The text arrived and was confirmed.
    Done,
    /// Nothing was sent, or the app refused: the next method may run.
    Refused,
    /// Sent, not confirmed: no later method may run.
    Unconfirmed,
}

/// How an app's ladder starts when nothing is remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seed {
    /// Native apps.
    Element,
    /// Browsers and web views.
    Paste,
    /// Remote-desktop clients.
    Keys,
}

const METHODS: [InsertMethod; 3] = [
    InsertMethod::Element,
    InsertMethod::Paste,
    InsertMethod::Keys,
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    method: Option<InsertMethod>,
    pinned: Option<InsertMethod>,
    last_used: Millis,
}

/// Which method last confirmed per app id. At most [`SinkMemory::APPS`]
/// entries; the least recently used is dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SinkMemory {
    apps: BTreeMap<String, Entry>,
}

impl SinkMemory {
    /// Most apps remembered.
    pub const APPS: usize = 500;

    /// The methods to try for `app`, in order (rule 7.15.2): a pinned
    /// method first; else the one remembered; else the seed; then the
    /// rest in the order `Element`, `Paste`, `Keys`, each once.
    pub fn order(&self, app: &str, seed: Seed) -> Vec<InsertMethod> {
        let seed = match seed {
            Seed::Element => InsertMethod::Element,
            Seed::Paste => InsertMethod::Paste,
            Seed::Keys => InsertMethod::Keys,
        };
        let entry = self.apps.get(app);
        let first = entry
            .and_then(|e| e.pinned.clone().or_else(|| e.method.clone()))
            .unwrap_or(seed);
        let mut out = vec![first];
        for m in METHODS {
            if !out.contains(&m) {
                out.push(m);
            }
        }
        out
    }

    /// Record that `method` confirmed for `app` at `now`.
    pub fn confirmed(&mut self, app: &str, method: InsertMethod, now: Millis) {
        let entry = self.entry(app, now);
        entry.method = Some(method);
        entry.last_used = now;
    }

    /// The person's fixed choice for `app`; `None` clears it.
    pub fn pin(&mut self, app: &str, method: Option<InsertMethod>) {
        let now = self.apps.get(app).map_or(0, |e| e.last_used);
        self.entry(app, now).pinned = method;
    }

    /// Forget everything (the shell's purge).
    pub fn clear(&mut self) {
        self.apps.clear();
    }

    fn entry(&mut self, app: &str, now: Millis) -> &mut Entry {
        if !self.apps.contains_key(app) && self.apps.len() >= Self::APPS {
            let oldest = self
                .apps
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                self.apps.remove(&k);
            }
        }
        self.apps.entry(app.to_owned()).or_insert(Entry {
            method: None,
            pinned: None,
            last_used: now,
        })
    }
}

/// The result of running a ladder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LadderEnd {
    /// The methods tried, in order.
    pub tried: Vec<InsertMethod>,
    /// The last method tried and what it did; `None`: no method was tried.
    pub last: Option<(InsertMethod, Attempt)>,
}

/// Try `order` with `attempt` until one is `Done` or `Unconfirmed`
/// (rule 7.15.3).
pub fn ladder(
    order: &[InsertMethod],
    attempt: &mut dyn FnMut(InsertMethod) -> Attempt,
) -> LadderEnd {
    let mut end = LadderEnd {
        tried: Vec::new(),
        last: None,
    };
    for method in order {
        end.tried.push(method.clone());
        let a = attempt(method.clone());
        end.last = Some((method.clone(), a));
        if a != Attempt::Refused {
            break;
        }
    }
    end
}

/// The facts the refusals depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RefusalFacts {
    /// The field is secure, or secure keyboard entry is on.
    pub secure: bool,
    /// The app is on the protected list.
    pub protected: bool,
    /// A focused field takes text.
    pub takes_text: bool,
    /// The helper may read the focused element.
    pub may_read: bool,
    /// The helper may post key events.
    pub may_post: bool,
    /// The focused element's selected text can be set.
    pub element_settable: bool,
}

/// The first refusal that applies, or `None` (rule 7.18.1).
pub fn refusal_order(f: &RefusalFacts) -> Option<&'static str> {
    if f.secure {
        Some(errors::TYPING_SECURE_FIELD)
    } else if f.protected {
        Some(errors::TYPING_PROTECTED_APP)
    } else if !f.takes_text {
        Some(errors::TYPING_NO_FIELD)
    } else if !f.may_read || !(f.element_settable || f.may_post) {
        Some(errors::SENSES_NOT_PERMITTED)
    } else {
        None
    }
}

#[cfg(test)]
#[path = "ladder_tests.rs"]
mod tests;
