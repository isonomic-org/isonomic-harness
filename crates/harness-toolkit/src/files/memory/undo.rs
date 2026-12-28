// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pre-images and undo in [`MemoryFs`]: a change keeps the places it
//! touches as they were, and its undo puts back those places only. An
//! undo waits for every later change on the same places to be undone
//! first, since putting back what it kept would replace that change and
//! leave the later undo restoring a state that no longer exists. A change
//! told to keep nothing keeps its places only: it is listed as not kept,
//! its undo is refused, and it holds its places against an earlier undo.
//! A kept change also notes what it left; an undo whose places hold
//! anything else now, changed some other way since, is refused rather
//! than replace it. An undone change is gone from the list; a forgotten
//! one (its session was purged) is not listed, though it still holds its
//! places.

use super::super::{Change, ChangeId, ChangeKind, ChangeState, FsError, FsResult, Place};
use super::{parent, under, MemoryFs, Node, Nodes, PreImage, State};
use harness_core::kits::files_errors as code;
use harness_core::{AppId, SessionId};

impl MemoryFs {
    /// Keep what is at and under `roots` before `by` changes them.
    pub(super) fn keep(
        s: &mut State,
        at: &Place,
        by: &ChangeId,
        roots: &[&str],
        trash: Option<String>,
        (what, kept): (ChangeKind, bool),
    ) {
        let existed = roots
            .iter()
            .map(|r| s.nodes.contains_key(&(at.folder.clone(), (*r).to_owned())))
            .collect();
        let nodes: Nodes = s
            .nodes
            .iter()
            .filter(|((f, p), _)| kept && *f == at.folder && roots.iter().any(|r| under(p, r)))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut made = Vec::new();
        for root in roots.iter().filter(|_| kept) {
            let mut p = parent(root);
            while !p.is_empty() && !s.nodes.contains_key(&(at.folder.clone(), p.to_owned())) {
                made.push(p.to_owned());
                p = parent(p);
            }
        }
        s.undo.push(PreImage {
            app: at.app.clone(),
            by: by.clone(),
            folder: at.folder.clone(),
            roots: roots.iter().map(|r| (*r).to_owned()).collect(),
            nodes,
            after: Nodes::new(),
            made,
            trash: trash.filter(|_| kept),
            what,
            existed,
            kept,
            forgotten: false,
            reverse: false,
        });
        s.clock += 1;
    }

    /// What is at and under `roots` in `folder` now.
    fn at_roots(s: &State, folder: &str, roots: &[String]) -> Nodes {
        let at = |(f, p): &(String, String)| f == folder && roots.iter().any(|r| under(p, r));
        let nodes = s.nodes.iter().filter(|(k, _)| at(k));
        nodes.map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    /// Note what the latest change left, once it is made.
    pub(super) fn left(s: &mut State) {
        // A change that keeps nothing keeps none of the content either.
        let Some(u) = s.undo.last().filter(|u| u.kept) else {
            return;
        };
        let after = Self::at_roots(s, &u.folder, &u.roots);
        if let Some(u) = s.undo.last_mut() {
            u.after = after;
        }
    }

    /// The first place of change `i` that no longer holds what it left,
    /// or a folder above one that is gone (but for those the change made)
    /// or no longer a folder. Told to overwrite, only the last counts: a
    /// place is put back over what is there, and a folder made again, but
    /// nothing goes inside a file.
    fn conflict(s: &State, i: usize, overwrite: bool) -> Option<(String, Why)> {
        let u = &s.undo[i];
        let now = Self::at_roots(s, &u.folder, &u.roots);
        let differs = |k: &&(String, String)| now.get(*k) != u.after.get(*k);
        if let Some((_, p)) = now.keys().chain(u.after.keys()).find(differs) {
            if !overwrite {
                return Some((p.clone(), Why::Changed));
            }
        }
        for root in &u.roots {
            let mut p = parent(root);
            while !p.is_empty() {
                match s.nodes.get(&(u.folder.clone(), p.to_owned())) {
                    Some(Node::Dir) => {}
                    None if overwrite || u.made.iter().any(|m| m == p) => {}
                    None => return Some((p.to_owned(), Why::Gone)),
                    Some(_) => return Some((p.to_owned(), Why::NotAFolder)),
                }
                p = parent(p);
            }
        }
        None
    }

    /// What was put at change `i`'s places some other way since and is
    /// there now: each topmost path that holds other than what it left.
    fn outside(s: &State, i: usize) -> Vec<String> {
        let u = &s.undo[i];
        let now = Self::at_roots(s, &u.folder, &u.roots);
        let mut moved: Vec<String> = Vec::new();
        for ((_, p), n) in &now {
            let other = u.after.get(&(u.folder.clone(), p.clone())) != Some(n);
            if other && !moved.iter().any(|m| under(p, m)) {
                moved.push(p.clone());
            }
        }
        moved
    }

    /// Why change `by` cannot be undone now, or which pre-image it is
    /// (`None`: there is nothing to undo).
    fn refusal(s: &State, app: &AppId, by: &ChangeId, overwrite: bool) -> FsResult<Option<usize>> {
        let Some(i) = s.undo.iter().rposition(|u| u.app == *app && u.by == *by) else {
            return Ok(None);
        };
        if s.undo[i].forgotten {
            return Ok(None);
        }
        let folder = &s.undo[i].folder;
        match s
            .links
            .get(app)
            .and_then(|l| l.iter().find(|f| f.id == *folder))
        {
            None => {
                return Err(FsError::new(
                    code::NOT_LINKED,
                    "Permission denied: the folder of this change is not linked.",
                ))
            }
            Some(f) if f.read_only => {
                return Err(FsError::new(
                    code::READ_ONLY,
                    format!("{} is linked for reading only.", f.label),
                ))
            }
            Some(_) => {}
        }
        if !s.undo[i].kept {
            return Err(FsError::new(
                code::NOT_UNDOABLE,
                "This change was made with nothing kept, so it cannot be undone.",
            ));
        }
        if let Some(path) = Self::later(s, i) {
            return Err(FsError::new(
                code::CHANGED_SINCE,
                format!("A later change touched {path}. Undo that change first."),
            ));
        }
        // Changed some other way since: putting back what was kept would
        // replace that change, so the undo is refused.
        if let Some((path, content)) = Self::conflict(s, i, overwrite) {
            let label = s
                .links
                .get(app)
                .and_then(|l| l.iter().find(|f| f.id == s.undo[i].folder))
                .map_or(String::new(), |f| format!("{}/", f.label));
            let why = match content {
                Why::Changed => {
                    "was changed since this change was made, so undoing it would overwrite that"
                }
                Why::Gone => "was removed since this change was made",
                Why::NotAFolder => "is no longer a folder, so nothing can be put back inside it",
            };
            return Err(FsError::new(
                code::UNDO_CONFLICT,
                format!("{label}{path} {why}. Nothing was undone."),
            ));
        }
        Ok(Some(i))
    }

    pub(super) fn undo_check_now(&self, app: &AppId, by: &ChangeId) -> FsResult<()> {
        Self::refusal(&self.state(), app, by, false).map(drop)
    }

    /// Undo `by`, keeping what it replaces under `under`, so the undo
    /// itself can be undone.
    pub(super) fn undo_keep_now(
        &self,
        app: &AppId,
        by: &ChangeId,
        under: &ChangeId,
        overwrite: bool,
    ) -> FsResult<()> {
        let before = {
            let s = self.state();
            let Some(i) = Self::refusal(&s, app, by, overwrite)? else {
                return Ok(());
            };
            let u = &s.undo[i];
            let nodes = Self::at_roots(&s, &u.folder, &u.roots);
            let existed = u
                .roots
                .iter()
                .map(|r| s.nodes.contains_key(&(u.folder.clone(), r.clone())));
            (
                u.folder.clone(),
                u.roots.clone(),
                nodes,
                existed.collect::<Vec<bool>>(),
            )
        };
        self.undo_now(app, by, overwrite)?;
        let mut s = self.state();
        let (folder, roots, nodes, existed) = before;
        let after = Self::at_roots(&s, &folder, &roots);
        s.undo.push(PreImage {
            app: app.clone(),
            by: under.clone(),
            folder,
            roots,
            nodes,
            after,
            made: Vec::new(),
            trash: None,
            what: ChangeKind::Write,
            existed,
            kept: true,
            forgotten: false,
            reverse: true,
        });
        Ok(())
    }

    pub(super) fn undo_now(&self, app: &AppId, by: &ChangeId, overwrite: bool) -> FsResult<()> {
        let mut s = self.state();
        let Some(i) = Self::refusal(&s, app, by, overwrite)? else {
            return Ok(());
        };
        // Told to overwrite, and it does: what is there now goes to the
        // Trash, never away, and the undo is noted with it.
        let changed = matches!(Self::conflict(&s, i, false), Some((_, Why::Changed)));
        let moved = match overwrite && changed {
            true => Some(Self::outside(&s, i)),
            false => None,
        };
        // Put back the places this change touched; the rest of the folder,
        // so another session's change elsewhere in it, stays.
        let pre = s.undo.remove(i);
        s.nodes
            .retain(|(f, p), _| !(*f == pre.folder && pre.roots.iter().any(|r| under(p, r))));
        if overwrite {
            // A folder above that was removed outside comes back.
            for (f, p) in pre.nodes.keys() {
                Self::make_parents(&mut s.nodes, f, p);
            }
        }
        let keys: Vec<_> = pre.nodes.keys().chain(pre.after.keys()).cloned().collect();
        for key in &keys {
            Self::touch(&mut s, key);
        }
        s.nodes.extend(pre.nodes);
        for dir in &pre.made {
            let key = (pre.folder.clone(), dir.clone());
            let holds = s
                .nodes
                .keys()
                .any(|(f, p)| *f == pre.folder && p != dir && under(p, dir));
            // A later change put something in the folder this one made, or
            // has a place in it still (moved or trashed out, to come back
            // with its undo): the folder goes with the first of them to be
            // undone after this one. Only a change after this one can hold
            // it: an earlier one was made before the folder was.
            let heir = s.undo[i..].iter_mut().find(|u| {
                !u.forgotten
                    && u.kept
                    && u.folder == pre.folder
                    && !u.made.contains(dir)
                    && u.roots.iter().any(|r| r != dir && under(r, dir))
            });
            let kept = heir.is_some();
            if let Some(u) = heir {
                u.made.push(dir.clone());
            }
            if !holds && !kept && s.nodes.get(&key) == Some(&Node::Dir) {
                s.nodes.remove(&key);
            }
        }
        if let Some(i) = pre
            .trash
            .and_then(|t| s.trash.iter().rposition(|x| *x == t))
        {
            s.trash.remove(i);
        }
        if let Some(moved) = moved {
            let names = moved.iter().map(|p| format!("{}/{p}", pre.folder));
            s.trash.extend(names);
            s.overwrote.push((by.clone(), moved));
        }
        s.clock += 1;
        Ok(())
    }
}

impl MemoryFs {
    /// The first of change `i`'s paths that a later change touched, by
    /// whichever session or app.
    fn later(s: &State, i: usize) -> Option<String> {
        let mine = &s.undo[i];
        s.undo[i + 1..].iter().find_map(|u| {
            (u.folder == mine.folder && !u.reverse)
                .then(|| {
                    mine.roots
                        .iter()
                        .find(|r| u.roots.iter().any(|o| overlap(r, o)))
                })
                .flatten()
                .cloned()
        })
    }

    pub(super) fn changes_now(&self, app: &AppId, session: &SessionId, max: usize) -> Vec<Change> {
        let s = self.state();
        let mine =
            |u: &PreImage| u.app == *app && u.by.session == *session && !u.forgotten && !u.reverse;
        (0..s.undo.len())
            .rev()
            .filter(|&i| mine(&s.undo[i]))
            .take(max)
            .map(|i| {
                let u = &s.undo[i];
                let state = match Self::later(&s, i) {
                    _ if !u.kept => ChangeState::NotKept,
                    Some(path) => ChangeState::Blocked(path),
                    None => match Self::conflict(&s, i, false) {
                        Some((path, _)) => ChangeState::Conflict(path),
                        None => ChangeState::Undoable,
                    },
                };
                Change {
                    by: u.by.clone(),
                    folder: u.folder.clone(),
                    paths: u.roots.clone(),
                    existed: u.existed.clone(),
                    what: u.what,
                    state,
                }
            })
            .collect()
    }
}

/// Why an undo would not put its places back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    /// A place holds something other than what the change left.
    Changed,
    /// A folder above a place is gone.
    Gone,
    /// A folder above a place is something else now.
    NotAFolder,
}

/// Whether two touched paths share a place: one is at or under the other.
fn overlap(a: &str, b: &str) -> bool {
    under(a, b) || under(b, a)
}

#[cfg(test)]
#[path = "undo_tests.rs"]
mod tests;
