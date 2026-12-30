// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the text rules may rely on of the language (rule 7.28).

use harness_core::capture::{Evidence, EvidenceKind};
use std::collections::BTreeMap;

/// The strongest language evidence (rule 7.28.2): the person's choice;
/// else the language of the most speech among the finals that name one;
/// else unknown. `segments`: each final's language and its audio length
/// in milliseconds.
pub fn evidence_for(selected: Option<&str>, segments: &[(Option<&str>, u64)]) -> Evidence {
    if let Some(tag) = selected.filter(|t| !t.trim().is_empty()) {
        return Evidence {
            kind: EvidenceKind::Selected,
            language: Some(tag.to_owned()),
        };
    }
    let mut heard: BTreeMap<&str, u64> = BTreeMap::new();
    for (language, ms) in segments {
        if let Some(l) = language.filter(|l| !l.trim().is_empty()) {
            *heard.entry(l).or_default() += ms;
        }
    }
    // The most speech; on equal time the first tag in order.
    let top = heard.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)));
    match top {
        Some((l, _)) => Evidence {
            kind: EvidenceKind::ModelDetected,
            language: Some((*l).to_owned()),
        },
        None => Evidence::unknown(),
    }
}

#[cfg(test)]
#[path = "language_tests.rs"]
mod tests;
