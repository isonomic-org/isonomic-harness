// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The language of each source (rule AUD-20): a short segment that differs
//! from the source's majority takes the majority.

use super::Source;
use harness_core::capture::LanguageShare;
use std::collections::BTreeMap;

/// A segment shorter than this follows its source's majority.
pub const SHORT_AUDIO_MS: u32 = 2_000;

/// Speech per language, per source.
#[derive(Clone, Debug, Default)]
pub(super) struct Languages {
    by: [BTreeMap<String, u64>; 2],
}

impl Languages {
    /// The language a segment is written with.
    pub(super) fn decide(
        &self,
        source: Source,
        heard: Option<String>,
        audio_ms: u32,
    ) -> Option<String> {
        let majority = self.majority(source);
        match (heard, majority) {
            (Some(h), Some(m)) if audio_ms < SHORT_AUDIO_MS && h != m => Some(m),
            (heard, _) => heard,
        }
    }

    /// Count a kept segment's speech.
    pub(super) fn count(&mut self, source: Source, language: Option<&str>, speech_ms: u64) {
        if let Some(l) = language {
            *self.by[source as usize].entry(l.to_owned()).or_default() += speech_ms;
        }
    }

    fn majority(&self, source: Source) -> Option<String> {
        let by = &self.by[source as usize];
        let best = by.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)));
        best.map(|(l, _)| l.clone())
    }

    /// Up to five tags with their whole percent of all speech, largest
    /// first, then by tag.
    pub(super) fn shares(&self) -> Vec<LanguageShare> {
        let mut all: BTreeMap<&str, u64> = BTreeMap::new();
        for (l, ms) in self.by.iter().flatten() {
            *all.entry(l).or_default() += ms;
        }
        let total: u64 = all.values().sum();
        let mut out: Vec<(&str, u64)> = all.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let share = |ms: u64| (ms * 100 + total / 2).checked_div(total).unwrap_or(0) as u8;
        let pick = out.into_iter().take(5);
        pick.map(|(l, ms)| LanguageShare {
            language: l.into(),
            percent: share(ms),
        })
        .collect()
    }
}
