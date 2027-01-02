// Copyright 2027 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The two system records the loop needs even when the most recent
//! compaction is many turns behind it. The session log is append-only.
//! A fork can inherit another session's sequence numbers, so use offsets.

use super::Session;
use crate::*;

#[derive(Default)]
pub(super) struct Index {
    preset: Option<usize>,
    policy: Option<MemoryPolicy>,
}

impl Index {
    pub(super) fn record(&mut self, position: usize, event: &Event) {
        let Event::System(system) = event else { return };
        if system.origin == SystemOrigin::Preset {
            self.preset = Some(position);
        }
        if system.origin == SystemOrigin::Context && system.memory_policy.is_some() {
            // A context from an earlier schema can omit this field. It
            // leaves the latest explicit policy in effect.
            self.policy = system.memory_policy.clone();
        }
    }

    pub(super) fn from_log(events: &[SessionEvent]) -> Self {
        let mut index = Self::default();
        for (position, event) in events.iter().enumerate() {
            index.record(position, &event.event);
        }
        index
    }

    fn preset<'a>(&self, events: &'a [SessionEvent]) -> Option<&'a str> {
        match &events.get(self.preset?)?.event {
            Event::System(system) => Some(&system.text),
            _ => None,
        }
    }
}

impl Session {
    pub(super) fn current_preset(&self) -> Option<&str> {
        self.system_index.preset(&self.events)
    }

    /// The last explicit memory policy on a context record.
    pub(crate) fn memory_policy(&self) -> Option<MemoryPolicy> {
        self.system_index.policy.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(
        owner: &str,
        seq: u64,
        origin: SystemOrigin,
        policy: Option<MemoryPolicy>,
    ) -> SessionEvent {
        SessionEvent {
            session: SessionId::new(owner),
            seq,
            at: 0,
            turn: None,
            step: None,
            event: Event::System(System {
                origin,
                text: format!("{owner}-{seq}"),
                context: None,
                memory: Vec::new(),
                memory_policy: policy,
                memory_layout: None,
            }),
        }
    }

    #[test]
    fn live_and_resumed_records_agree_at_every_fork_boundary() {
        use MemoryPolicy::{Used, Withheld};
        use SystemOrigin::{Context, Notice, Preset};
        let log = [
            record("parent", 1, Preset, None),
            record("parent", 2, Context, Some(Used)),
            record("fork", 1, Notice, None),
            record("fork", 2, Context, None),
            record("fork", 3, Preset, None),
            record("fork", 4, Context, Some(Withheld)),
        ];
        for split in 0..=log.len() {
            let mut index = Index::from_log(&log[..split]);
            for end in split..=log.len() {
                let history = &log[..end];
                let expected_text = history.iter().rev().find_map(|e| match &e.event {
                    Event::System(s) if s.origin == Preset => Some(s.text.as_str()),
                    _ => None,
                });
                let expected_policy = history.iter().rev().find_map(|e| match &e.event {
                    Event::System(s) if s.origin == Context => s.memory_policy.clone(),
                    _ => None,
                });
                assert_eq!(index.preset(history), expected_text);
                assert_eq!(index.policy, expected_policy);
                if let Some(next) = log.get(end) {
                    index.record(end, &next.event);
                }
            }
        }
    }
}
