// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What changed between two views of one window. Two lines are the same
//! element when they have the same key: role, name, the key of the parent
//! line, and the count of earlier siblings with the same role and name.
//! Value, states, ref and depth are not part of the key. The diff is
//! computed by the harness, so every backend gives the same text.

use super::lines::{format_line, Line};
use std::collections::HashMap;

/// What changed between two views of one window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    /// Lines of new elements, in the order of the new view.
    pub added: Vec<Line>,
    /// The new line of each changed element, in the order of the new view.
    pub changed: Vec<Line>,
    /// The old line of each removed element, without its ref, in the order
    /// of the old view.
    pub removed: Vec<Line>,
    /// Over half of the lines differ, or there was no old view.
    pub whole: bool,
    /// Where each changed and removed element was in the old view.
    from: (Vec<usize>, Vec<usize>),
    /// The parent's name of each written line, added, changed then removed.
    parents: Vec<Option<String>>,
}

/// The key of every line and the name of its parent.
fn keys(lines: &[Line]) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = Vec::with_capacity(lines.len());
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        let parent = (0..i).rev().find(|j| lines[*j].depth < l.depth);
        let (pkey, pname) = match parent {
            Some(j) => (out[j].0.clone(), lines[j].name.clone()),
            None => (String::new(), None),
        };
        let base = format!(
            "{pkey}\u{1}{}\u{2}{}",
            l.role,
            l.name.as_deref().unwrap_or("\u{3}")
        );
        let n = seen.entry(base.clone()).or_default();
        out.push((format!("{base}\u{4}{n}"), pname));
        *n += 1;
    }
    out
}

/// Compare by identity.
pub fn diff(old: Option<&[Line]>, new: &[Line]) -> Diff {
    let mut d = Diff {
        added: Vec::new(),
        changed: Vec::new(),
        removed: Vec::new(),
        whole: old.is_none(),
        from: (Vec::new(), Vec::new()),
        parents: Vec::new(),
    };
    let Some(old) = old else { return d };
    let old_keys = keys(old);
    let new_keys = keys(new);
    let at: HashMap<&str, usize> = (old_keys.iter().enumerate())
        .map(|(i, (k, _))| (k.as_str(), i))
        .collect();
    let mut parents = (Vec::new(), Vec::new());
    for (l, (k, parent)) in new.iter().zip(&new_keys) {
        match at.get(k.as_str()) {
            None => {
                d.added.push(l.clone());
                parents.0.push(parent.clone());
            }
            Some(&i) if old[i].value != l.value || old[i].states != l.states => {
                d.changed.push(l.clone());
                d.from.0.push(i);
                parents.1.push(parent.clone());
            }
            Some(_) => {}
        }
    }
    let now: HashMap<&str, ()> = new_keys.iter().map(|(k, _)| (k.as_str(), ())).collect();
    d.parents = parents.0;
    d.parents.extend(parents.1);
    for (i, (l, (k, parent))) in old.iter().zip(&old_keys).enumerate() {
        if !now.contains_key(k.as_str()) {
            d.removed.push(Line {
                r#ref: None,
                ..l.clone()
            });
            d.from.1.push(i);
            d.parents.push(parent.clone());
        }
    }
    let differ = d.added.len() + d.changed.len() + d.removed.len();
    d.whole = 2 * differ > old.len().max(new.len());
    d
}

impl Diff {
    /// Nothing changed.
    pub(crate) fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.removed.is_empty()
    }
}

/// The text of a diff; the caller writes the whole view when `d.whole`.
/// Lines are written at depth 0; two written lines that are equal each
/// end with the name of their parent.
pub fn render(d: &Diff, app: &str, window: &str) -> String {
    let mut out = format!(
        "Changes in {app} \"{window}\": {} added, {} changed, {} removed.",
        d.added.len(),
        d.changed.len(),
        d.removed.len()
    );
    let flat = |l: &Line| {
        format_line(&Line {
            depth: 0,
            ..l.clone()
        })
    };
    let marked = (d.added.iter().map(|l| ("+ ", l)))
        .chain(d.changed.iter().map(|l| ("~ ", l)))
        .chain(d.removed.iter().map(|l| ("- ", l)));
    let written: Vec<(&str, String)> = marked.map(|(m, l)| (m, flat(l))).collect();
    for (i, (mark, line)) in written.iter().enumerate() {
        out.push('\n');
        out.push_str(mark);
        out.push_str(line);
        let twin = written
            .iter()
            .enumerate()
            .any(|(j, w)| j != i && w == &written[i]);
        if let (true, Some(Some(parent))) = (twin, d.parents.get(i)) {
            out.push_str(&format!(" in \"{parent}\""));
        }
    }
    out
}

/// `old` with `d` applied, as a multiset of lines without refs and depth.
pub fn apply(old: &[Line], d: &Diff) -> Vec<Line> {
    let bare = |l: &Line| Line {
        depth: 0,
        r#ref: None,
        ..l.clone()
    };
    let gone = |i: &usize| d.from.0.contains(i) || d.from.1.contains(i);
    let kept = (0..old.len()).filter(|i| !gone(i)).map(|i| bare(&old[i]));
    let mut out: Vec<Line> = kept.collect();
    out.extend(d.changed.iter().chain(&d.added).map(bare));
    out
}
