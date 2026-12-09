// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pre-images and undo in [`MemoryFs`]: a change keeps the places it
//! touches as they were, and its undo puts back those places only. An
//! undo waits for every later change on the same places to be undone
//! first, since putting back what it kept would replace that change and
//! leave the later undo restoring a state that no longer exists.

use super::super::{ChangeId, FsError, FsResult, Place};
use super::{parent, under, MemoryFs, Node, PreImage, State};
use harness_core::kits::files_errors as code;
use harness_core::AppId;

impl MemoryFs {
    /// Keep what is at and under `roots` before `by` changes them.
    pub(super) fn keep(
        s: &mut State,
        at: &Place,
        by: &ChangeId,
        roots: &[&str],
        trash: Option<String>,
    ) {
        let nodes = s
            .nodes
            .iter()
            .filter(|((f, p), _)| *f == at.folder && roots.iter().any(|r| under(p, r)))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut made = Vec::new();
        for root in roots {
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
            made,
            trash,
            forgotten: false,
        });
        s.clock += 1;
    }

    pub(super) fn undo_now(&self, app: &AppId, by: &ChangeId) -> FsResult<()> {
        let mut s = self.state();
        let Some(i) = s.undo.iter().rposition(|u| u.app == *app && u.by == *by) else {
            return Ok(());
        };
        if s.undo[i].forgotten {
            return Ok(());
        }
        let later = s.undo[i + 1..].iter().find_map(|u| {
            let mine = &s.undo[i];
            (u.folder == mine.folder)
                .then(|| {
                    mine.roots
                        .iter()
                        .find(|r| u.roots.iter().any(|o| overlap(r, o)))
                })
                .flatten()
        });
        if let Some(path) = later {
            return Err(FsError::new(
                code::CHANGED_SINCE,
                format!("A later change touched {path}. Undo that change first."),
            ));
        }
        // Put back the places this change touched; the rest of the folder,
        // and so another session's change elsewhere in it, stays.
        let pre = s.undo.remove(i);
        s.nodes
            .retain(|(f, p), _| !(*f == pre.folder && pre.roots.iter().any(|r| under(p, r))));
        s.nodes.extend(pre.nodes);
        for dir in &pre.made {
            let key = (pre.folder.clone(), dir.clone());
            let holds = s
                .nodes
                .keys()
                .any(|(f, p)| *f == pre.folder && p != dir && under(p, dir));
            if !holds && s.nodes.get(&key) == Some(&Node::Dir) {
                s.nodes.remove(&key);
            } else if holds {
                // A later change put something in the folder this one made:
                // the folder goes with the last of them to be undone.
                let heir = s.undo.iter_mut().find(|u| {
                    !u.forgotten && u.folder == pre.folder && u.roots.iter().any(|r| under(r, dir))
                });
                if let Some(u) = heir.filter(|u| !u.made.contains(dir)) {
                    u.made.push(dir.clone());
                }
            }
        }
        if let Some(i) = pre
            .trash
            .and_then(|t| s.trash.iter().rposition(|x| *x == t))
        {
            s.trash.remove(i);
        }
        s.clock += 1;
        Ok(())
    }
}

/// Whether two touched paths share a place: one is at or under the other.
fn overlap(a: &str, b: &str) -> bool {
    under(a, b) || under(b, a)
}
