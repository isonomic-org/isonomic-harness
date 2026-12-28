// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `memory_search`: every word of the query, on the shelves the session
//! reads, at most five, as lines that end in a reference.

use crate::recall::Recall;
use harness_core::kits::memory::memory_errors as codes;
use harness_core::text::{utc_day, words};
use harness_core::*;
use harness_memory::find::rank;
use harness_memory::ops::{one_line, scope_word};
use harness_memory::{Memory, QUERY_MAX, SEARCH_LIMIT};
use harness_policy::memory::MemoryAccess;
use harness_tools::{ToolCtx, ToolDone};

const BAD_QUERY: &str = "query is 1 to 200 bytes and needs a letter or digit.";

/// The start of a result line: `m_1 | user | 2026-11-02 | `, with
/// `agent (unchecked)` for a tainted note.
pub(crate) fn line_start(m: &Memory) -> String {
    let word = scope_word(&m.place.scope);
    let scope = match m.tainted {
        true => format!("{word} (unchecked)"),
        false => word.to_owned(),
    };
    format!("{} | {scope} | {} | ", m.reference.id, utc_day(m.at))
}

pub(crate) async fn run(
    recall: &Recall,
    input: &Value,
    cx: &ToolCtx,
    access: &MemoryAccess,
) -> ToolDone {
    let query = one_line(input.get("query").and_then(Value::as_str).unwrap_or(""));
    if query.is_empty() || query.len() > QUERY_MAX || words(&query).is_empty() {
        return ToolDone::error(codes::INVALID, BAD_QUERY);
    }
    let want = match input.get("scope").and_then(Value::as_str).map(str::trim) {
        None | Some("") => None,
        Some("user") => Some(MemoryScope::User),
        Some("app") => Some(MemoryScope::App),
        Some("agent") => Some(MemoryScope::Agent),
        Some(_) => return ToolDone::error(codes::INVALID, "scope is user, app or agent."),
    };
    let store = recall.store();
    let mut entries = Vec::new();
    for place in access
        .read
        .iter()
        .filter(|p| want.as_ref().is_none_or(|w| &p.scope == w))
    {
        entries.extend(store.list(place).await);
    }
    let (ids, more) = rank(&entries, &query, SEARCH_LIMIT);
    if ids.is_empty() {
        return ToolDone::error(codes::NONE, "No memory matches.");
    }
    store.touch(&ids, cx.now).await;
    let found: Vec<&Memory> = ids
        .iter()
        .filter_map(|id| entries.iter().find(|m| &m.reference.id == id))
        .collect();
    if found.iter().any(|m| !access.writes(&m.place)) {
        recall.read_shared(&cx.session);
    }
    let mut done = ToolDone::ok("");
    done.content.clear();
    for (i, m) in found.iter().enumerate() {
        let gap = if i == 0 { "" } else { "\n" };
        done.content
            .push(Block::text(format!("{gap}{}", line_start(m))));
        done.content.push(Block::MemoryRef(m.reference()));
    }
    if more > 0 {
        done.content
            .push(Block::text(format!("\n{more} more: narrow the query")));
    }
    let mut meta = vec![(
        "memory",
        Value::object([
            ("found", Value::from(found.len() as u64)),
            ("more", Value::from(more as u64)),
        ]),
    )];
    if found.iter().any(|m| m.tainted) {
        meta.push(("untrusted", Value::Bool(true)));
    }
    done.meta = Some(Value::object(meta));
    done
}
