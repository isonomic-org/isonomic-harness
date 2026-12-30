// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files a turn changed, from the log alone (rule 21.6 of the files
//! doc), for the person's list of changes and its Undo control.

use crate::agent_types::{ChangeKind, TurnChange, TurnChanges};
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

/// The files `log` changed (in `turn` only, when given), one group per
/// file in the order first changed, with the calls in `undone` not kept.
fn groups(log: &[SessionEvent], turn: Option<&TurnId>, undone: &BTreeSet<CallId>) -> Vec<Group> {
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
        if !CHANGING.contains(&tool) {
            continue;
        }
        let meta = r.meta.clone().unwrap_or(Value::Null);
        let Some(path) = meta.get("path").and_then(Value::as_str) else {
            continue;
        };
        let at = match groups.iter().position(|g| g.path == path) {
            Some(i) => i,
            None => {
                let made = meta.get("created") == Some(&Value::Bool(true));
                let created = tool == "write_file" && (made || text_of(r).starts_with("Created"));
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
    groups
}

/// The tools whose results change files.
const CHANGING: [&str; 4] = ["write_file", "edit_file", "move_path", "trash_path"];

/// The changed files of `log` (of `turn` only, when given), with the
/// calls in `undone` reported not undoable.
pub(crate) fn changed_files(
    log: &[SessionEvent],
    turn: Option<&TurnId>,
    undone: &BTreeSet<CallId>,
) -> Vec<ChangedFile> {
    let mut rows: Vec<ChangedFile> = groups(log, turn, undone)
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

/// The most entries of [`TurnChanges`].
const MOST_CHANGES: usize = 200;

/// The files one turn's events changed, by path, with line counts summed
/// from the calls' meta, and how many commands the turn ran.
pub fn changes_of(turn: &[SessionEvent]) -> TurnChanges {
    let small = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
    let mut changes: Vec<TurnChange> = groups(turn, None, &BTreeSet::new())
        .into_iter()
        .map(|g| TurnChange {
            kind: match () {
                _ if g.created => ChangeKind::Created,
                _ if g.trashed => ChangeKind::Deleted,
                _ if g.moved => ChangeKind::Moved,
                _ => ChangeKind::Edited,
            },
            added: small(g.added),
            removed: small(g.removed),
            call: g.by.last().cloned().unwrap_or_else(|| CallId::from("")),
            path: g.path,
        })
        .collect();
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let more = small(changes.len().saturating_sub(MOST_CHANGES) as u64);
    changes.truncate(MOST_CHANGES);
    let commands: BTreeSet<&CallId> = turn
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolCall(c) if c.tool == "run_command" => Some(&c.call),
            _ => None,
        })
        .collect();
    let ran = turn.iter().filter(|e| match &e.event {
        Event::ToolResult(r) => commands.contains(&r.call) && r.outcome == ToolOutcome::Ok,
        _ => false,
    });
    TurnChanges {
        changes,
        more,
        commands: small(ran.count() as u64),
    }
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

    /// The files a turn changed, with line counts, and how many commands
    /// it ran (AGT-20).
    pub fn turn_changes(
        &self,
        caller: &Caller,
        session: &SessionId,
        turn: &TurnId,
    ) -> Fut<'_, TurnChanges> {
        let (me, caller, session, turn) = (
            self.0.clone(),
            caller.clone(),
            session.clone(),
            turn.clone(),
        );
        Box::pin(async move {
            // Another app's session is refused, not hidden.
            let row = me.deps.store.get_meta(&session).await?;
            if row.is_some_and(|m| !caller.scope.sees(&m.app)) {
                return Err(HostError::Unauthorized);
            }
            let slot = me.load(&caller, &session).await?;
            let lp = lock(&slot.lp);
            let events: Vec<SessionEvent> = (lp.events().iter())
                .filter(|e| e.turn.as_ref() == Some(&turn))
                .cloned()
                .collect();
            if events.is_empty() {
                return Err(HostError::NotFound);
            }
            Ok(changes_of(&events))
        })
    }
}
