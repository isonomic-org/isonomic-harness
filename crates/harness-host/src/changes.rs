// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files a turn changed, from the log alone (rule 21.6 of the files
//! doc), for the person's list of changes and its Undo control.

use crate::exec::lock;
use crate::host::Host;
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use std::collections::{BTreeMap, BTreeSet};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// One file a turn changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    /// Its logical path now (after any move).
    pub path: String,
    /// What became of it.
    pub state: ChangeState,
    /// How many calls changed it.
    pub calls: u32,
    /// Lines added, summed over the calls.
    pub added: u64,
    /// Lines removed, summed over the calls.
    pub removed: u64,
    /// Every one of those calls kept a copy and none was undone since.
    pub undoable: bool,
    /// The calls, oldest first, for the Undo control.
    pub by: Vec<CallId>,
}

/// What became of a file in a turn. The first matching row wins:
/// trashed, moved, created, changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChangeState {
    /// The turn made it.
    Created,
    /// The turn changed it.
    Changed,
    /// The turn moved it.
    Moved,
    /// The turn moved it to the Trash.
    Trashed,
}

/// One file's calls so far.
struct Group {
    path: String,
    created: bool,
    moved: bool,
    trashed: bool,
    added: u64,
    removed: u64,
    kept: bool,
    by: Vec<CallId>,
}

fn count(meta: &Value, key: &str) -> u64 {
    match meta.get(key) {
        Some(Value::Number(Number::Unsigned(n))) => *n,
        _ => 0,
    }
}

fn text_of(r: &ToolResult) -> String {
    r.content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.as_str(),
            _ => "",
        })
        .collect()
}

/// The changed files of `log` (of `turn` only, when given), with the
/// calls in `undone` reported not undoable.
pub(crate) fn changed_files(
    log: &[SessionEvent],
    turn: Option<&TurnId>,
    undone: &BTreeSet<CallId>,
) -> Vec<ChangedFile> {
    let mut tools: BTreeMap<&CallId, &str> = BTreeMap::new();
    let mut groups: Vec<Group> = Vec::new();
    let in_turn = |e: &SessionEvent| turn.is_none() || e.turn.as_ref() == turn;
    for e in log.iter().filter(|e| in_turn(e)) {
        let r = match &e.event {
            Event::ToolCall(c) => {
                tools.insert(&c.call, c.tool.as_str());
                continue;
            }
            Event::ToolResult(r) if r.outcome == ToolOutcome::Ok => r,
            _ => continue,
        };
        let Some(tool) = tools.get(&r.call).copied() else {
            continue;
        };
        if !["write_file", "edit_file", "move_path", "trash_path"].contains(&tool) {
            continue;
        }
        let meta = r.meta.clone().unwrap_or(Value::Null);
        let Some(path) = meta.get("path").and_then(Value::as_str) else {
            continue;
        };
        let at = match groups.iter().position(|g| g.path == path) {
            Some(i) => i,
            None => {
                let created = tool == "write_file" && text_of(r).starts_with("Created");
                groups.push(Group {
                    path: path.to_owned(),
                    created,
                    moved: false,
                    trashed: false,
                    added: 0,
                    removed: 0,
                    kept: true,
                    by: Vec::new(),
                });
                groups.len() - 1
            }
        };
        let g = &mut groups[at];
        g.added += count(&meta, "added");
        g.removed += count(&meta, "removed");
        g.kept &= meta.get("pre_image").is_some() && !undone.contains(&r.call);
        g.by.push(r.call.clone());
        g.trashed = tool == "trash_path";
        if tool == "move_path" {
            g.moved = true;
            if let Some(to) = meta.get("to").and_then(Value::as_str) {
                g.path = to.to_owned();
            }
        }
    }
    let mut rows: Vec<ChangedFile> = groups
        .into_iter()
        .map(|g| ChangedFile {
            state: match () {
                _ if g.trashed => ChangeState::Trashed,
                _ if g.moved => ChangeState::Moved,
                _ if g.created => ChangeState::Created,
                _ => ChangeState::Changed,
            },
            calls: u32::try_from(g.by.len()).unwrap_or(u32::MAX),
            path: g.path,
            added: g.added,
            removed: g.removed,
            undoable: g.kept,
            by: g.by,
        })
        .collect();
    rows.sort_by(|a, b| (a.state, &a.path).cmp(&(b.state, &b.path)));
    rows
}

impl Host {
    /// The files a turn changed (or the whole session with `turn: None`),
    /// from the log alone, created files first, then changed, moved and
    /// trashed ones, each by path.
    pub fn session_changes<'a>(
        &'a self,
        caller: &'a Caller,
        session: &'a SessionId,
        turn: Option<&'a TurnId>,
    ) -> Fut<'a, Vec<ChangedFile>> {
        let me = self.0.clone();
        Box::pin(async move {
            let slot = me.load(caller, session).await?;
            let lp = lock(&slot.lp);
            let mut undone: BTreeSet<CallId> = lock(&me.state)
                .undone
                .iter()
                .filter(|(s, _)| s == session)
                .map(|(_, c)| c.clone())
                .collect();
            undone.extend(crate::files_undo::undone_by_model(lp.events()));
            Ok(changed_files(lp.events(), turn, &undone))
        })
    }
}
