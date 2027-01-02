// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The repeat stub (MEM-36): what `skill_view` showed a session since its
//! last compaction, so the same part at the same hash is not shown twice.

use harness_core::value::Value;
use harness_core::*;
use std::collections::{BTreeMap, BTreeSet};

/// One thing `skill_view` showed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loaded {
    /// The skill's name.
    pub skill: String,
    /// The file shown; empty for the instructions.
    pub file: String,
    /// The part shown, from 1.
    pub part: u32,
    /// The skill's hash when it was shown.
    pub hash: String,
}

impl Loaded {
    /// What a user event brought into the model's history.
    pub(crate) fn from_block(block: &Block) -> Option<Self> {
        let Block::Skill(s) = block else {
            return None;
        };
        Some(Self {
            skill: s.name.clone(),
            file: String::new(),
            part: s.part,
            hash: s.hash.clone(),
        })
    }

    /// What a `skill_view` result's meta says it showed.
    pub fn from_meta(meta: &Value) -> Option<Self> {
        let s = |k: &str| meta.get(k).and_then(Value::as_str).map(str::to_owned);
        let part = match meta.get("part") {
            Some(Value::Number(Number::Unsigned(n))) => *n as u32,
            _ => return None,
        };
        Some(Self {
            skill: s("skill")?,
            file: s("file").unwrap_or_default(),
            part,
            hash: s("hash")?,
        })
    }
}

/// What the log shows as loaded since its last `compacted` event: ok
/// `skill_view` results and skills attached to user messages.
pub fn from_log(events: &[SessionEvent]) -> BTreeSet<Loaded> {
    let from = events
        .iter()
        .rposition(|e| matches!(e.event, Event::Compacted(_)))
        .map_or(0, |at| at + 1);
    let mut calls = BTreeMap::new();
    let mut out = BTreeSet::new();
    for e in &events[from..] {
        match &e.event {
            Event::User(user) => out.extend(user.content.iter().filter_map(Loaded::from_block)),
            Event::ToolCall(c) => {
                calls.insert(c.call.clone(), c.tool.clone());
            }
            Event::ToolResult(r) if r.outcome == ToolOutcome::Ok => {
                let view = calls.get(&r.call).is_some_and(|t| t == "skill_view");
                if let Some(l) = r.meta.as_ref().filter(|_| view).and_then(Loaded::from_meta) {
                    out.insert(l);
                }
            }
            _ => {}
        }
    }
    out
}

/// "Already loaded above (part 1 of 2). Nothing changed."
pub fn stub(part: u32, parts: u32) -> String {
    format!("Already loaded above (part {part} of {parts}). Nothing changed.")
}
