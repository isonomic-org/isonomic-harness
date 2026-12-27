// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What [`MemoryFs`] does for each call, under its one lock: where a place
//! really is, listings, reads and the three changes.

use super::super::contract::v2::{Meddle, Moment};
use super::super::text::thousands;
use super::super::{ChangeId, ChangeKind, Entry, FsError, FsResult, Place, Version, WriteOpts};
use super::{join, parent, under, Key, MemoryFs, Node, State};
use crate::files::tools::READ_MAX;
use harness_core::kits::files_errors as code;

impl MemoryFs {
    /// `path` as stored in `folder`: in a case-blind folder, the spelling
    /// of an entry whose name differs only in letter case.
    pub(super) fn canon(s: &State, folder: &str, path: &str) -> String {
        if !s.blind.iter().any(|f| f == folder) || path.is_empty() {
            return path.to_owned();
        }
        let key = (folder.to_owned(), path.to_owned());
        if s.nodes.contains_key(&key) {
            return path.to_owned();
        }
        let low = path.to_lowercase();
        let found = s
            .nodes
            .keys()
            .find(|(f, p)| f == folder && p.to_lowercase() == low);
        found.map_or_else(|| path.to_owned(), |(_, p)| p.clone())
    }

    /// Where `at` really is: the folder must still be linked for the app,
    /// and every link on the way must stay inside the folder.
    pub(super) fn locate(s: &State, at: &Place) -> FsResult<String> {
        let linked = s
            .links
            .get(&at.app)
            .and_then(|l| l.iter().find(|f| f.id == at.folder));
        if linked.is_none() {
            return Err(FsError::new(
                code::NOT_LINKED,
                format!("Permission denied: {} is not a linked folder.", at.label),
            ));
        }
        let outside = || {
            FsError::new(
                code::OUTSIDE_FOLDER,
                format!("{} leads out of {}.", at.logical(), at.label),
            )
        };
        let mut path = at.path.clone();
        for _ in 0..16 {
            let mut so_far = String::new();
            let mut jumped = None;
            for seg in path.split('/').filter(|s| !s.is_empty()) {
                so_far = Self::canon(s, &at.folder, &join(&so_far, seg));
                match s.nodes.get(&(at.folder.clone(), so_far.clone())) {
                    Some(Node::Link(Some((f, to)))) if *f == at.folder => {
                        jumped = Some((so_far.len(), to.clone()));
                        break;
                    }
                    Some(Node::Link(_)) => return Err(outside()),
                    Some(Node::Dir) | None => {}
                    Some(_) if so_far.len() < path.len() => {
                        return Err(FsError::new(
                            code::NOT_FOUND,
                            format!("{so_far} in {} is a file, not a folder.", at.label),
                        ))
                    }
                    _ => {}
                }
            }
            match jumped {
                None => {
                    let real = Place {
                        path: so_far.clone(),
                        ..at.clone()
                    };
                    if real.in_vcs() {
                        return Err(FsError::new(
                            code::PROTECTED,
                            "Version-control metadata is not read or changed by these tools.",
                        ));
                    }
                    return Ok(so_far);
                }
                Some((len, to)) => {
                    let joined = format!("{to}{}", &path[len.min(path.len())..]);
                    path = joined.trim_start_matches('/').to_owned();
                }
            }
        }
        Err(outside())
    }

    pub(super) fn writable(s: &State, at: &Place) -> FsResult<String> {
        let path = Self::locate(s, at)?;
        let read_only = s.links[&at.app]
            .iter()
            .find(|f| f.id == at.folder)
            .is_some_and(|f| f.read_only);
        if read_only {
            return Err(FsError::new(
                code::READ_ONLY,
                format!("{} is linked for reading only.", at.label),
            ));
        }
        let real = Place {
            path: path.clone(),
            ..at.clone()
        };
        if at.protected() || real.protected() || path.is_empty() {
            return Err(FsError::new(
                code::PROTECTED,
                format!("{} is not changed by these tools.", at.logical()),
            ));
        }
        Ok(path)
    }

    /// A folder that holds a protected place is not moved or trashed.
    fn holds_no_protected(s: &State, at: &Place, path: &str) -> FsResult<()> {
        let held = s.nodes.keys().any(|(f, p)| {
            let inside = Place {
                path: p.clone(),
                ..at.clone()
            };
            *f == at.folder && under(p, path) && inside.protected()
        });
        if held {
            return Err(FsError::new(
                code::PROTECTED,
                format!("{} holds a protected place.", at.logical()),
            ));
        }
        Ok(())
    }

    pub(super) fn node(s: &State, folder: &str, path: &str) -> Option<Node> {
        if path.is_empty() {
            return Some(Node::Dir);
        }
        s.nodes.get(&(folder.to_owned(), path.to_owned())).cloned()
    }

    pub(super) fn missing(at: &Place) -> FsError {
        FsError::new(code::NOT_FOUND, format!("Nothing is at {}.", at.logical()))
    }

    fn entry(s: &State, key: &Key, name: &str, n: &Node) -> Entry {
        let modified = s.mtimes.get(key).map_or(s.clock, |m| *m as i64);
        Entry {
            name: name.to_owned(),
            dir: matches!(n, Node::Dir),
            size: match n {
                Node::File(t) => t.len() as u64,
                Node::Hollow(n) => *n,
                _ => 0,
            },
            modified,
        }
    }

    pub(super) fn stat_now(&self, at: &Place) -> FsResult<Option<Entry>> {
        let s = self.state();
        let path = Self::locate(&s, at)?;
        let key = (at.folder.clone(), path.clone());
        let name = path.rsplit('/').next().filter(|n| !n.is_empty());
        let name = name.unwrap_or(&at.label).to_owned();
        Ok(Self::node(&s, &at.folder, &path).map(|n| Self::entry(&s, &key, &name, &n)))
    }

    pub(super) fn list_now(&self, at: &Place) -> FsResult<Vec<Entry>> {
        let s = self.state();
        let path = Self::locate(&s, at)?;
        match Self::node(&s, &at.folder, &path) {
            None => return Err(Self::missing(at)),
            Some(Node::Dir) => {}
            Some(_) => {
                return Err(FsError::new(
                    code::NOT_FOUND,
                    format!("{} is a file, not a folder.", at.logical()),
                ))
            }
        }
        Ok(s.nodes
            .iter()
            .filter(|((f, p), _)| *f == at.folder && !p.is_empty() && parent(p) == path)
            .map(|(k, n)| Self::entry(&s, k, k.1.rsplit('/').next().unwrap_or(&k.1), n))
            .collect())
    }

    pub(super) fn read_now(&self, at: &Place, max: usize) -> FsResult<String> {
        let mut s = self.state();
        let path = Self::locate(&s, at)?;
        let not_text = || {
            FsError::new(
                code::NOT_TEXT,
                format!("{} is not a text file.", at.logical()),
            )
        };
        match Self::node(&s, &at.folder, &path) {
            Some(Node::File(t)) if t.len() > max => Err(FsError::new(
                code::TOO_LARGE,
                format!("{} is {} bytes; the limit is {max}.", at.logical(), t.len()),
            )),
            Some(Node::Hollow(n)) if n > max as u64 => Err(FsError::new(
                code::TOO_LARGE,
                format!("{} is {n} bytes; the limit is {max}.", at.logical()),
            )),
            Some(Node::File(t)) if t.contains(&0) => Err(not_text()),
            Some(Node::File(t)) => {
                s.opened.push(format!("{}/{path}", at.folder));
                String::from_utf8(t).map_err(|_| not_text())
            }
            Some(Node::Dir) => Err(FsError::new(
                code::NOT_TEXT,
                format!("{} is a folder.", at.logical()),
            )),
            Some(_) => Err(not_text()),
            None => Err(Self::missing(at)),
        }
    }

    /// The version a place has now, if a file is there.
    pub(super) fn version_of(s: &State, key: &Key) -> Option<Version> {
        match s.nodes.get(key) {
            Some(Node::File(_) | Node::Hollow(_) | Node::Special) => {
                let n = s.versions.get(key).copied().unwrap_or(0);
                Some(Version(format!("m{n}")))
            }
            _ => None,
        }
    }

    /// The first meddle waiting for `at`, done now.
    fn meddle_now(s: &mut State, at: Moment) -> Option<FsError> {
        let i = s.meddles.iter().position(|(m, _)| *m == at)?;
        match s.meddles.remove(i).1 {
            Meddle::Put { folder, path, text } => {
                Self::set(s, (folder.into(), path.into()), Node::File(text.into()));
                None
            }
            Meddle::Fail => Some(FsError::new(
                code::STALE,
                "The change failed; nothing was changed.",
            )),
        }
    }

    /// Whether the file at `key` may be written now: its state as asked.
    fn check(s: &State, at: &Place, key: &Key, opts: &WriteOpts) -> FsResult<()> {
        let now = s.nodes.get(key);
        let stale = || {
            FsError::new(
                code::STALE,
                format!("{} changed since it was read. Read it again.", at.logical()),
            )
        };
        if opts.create && now.is_some() {
            return Err(stale());
        }
        if let Some(v) = &opts.expected {
            if Self::version_of(s, key).as_ref() != Some(v) {
                return Err(stale());
            }
        }
        if let Some(read) = &opts.expect {
            if !matches!(now, Some(Node::File(t)) if t == read.as_bytes()) {
                return Err(FsError::new(
                    code::CHANGED,
                    format!(
                        "{} changed since it was read. Read it again, then make the change.",
                        at.logical()
                    ),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn write_now(
        &self,
        at: &Place,
        text: &str,
        opts: &WriteOpts,
        by: &ChangeId,
    ) -> FsResult<Version> {
        let mut s = self.state();
        let path = Self::writable(&s, at)?;
        let key = (at.folder.clone(), path.clone());
        let old = match s.nodes.get(&key) {
            Some(Node::Dir) => {
                return Err(FsError::new(
                    code::EXISTS,
                    format!("{} is a folder.", at.logical()),
                ))
            }
            Some(Node::File(b)) => Some(b.clone()),
            Some(_) => {
                let m = format!("{} is not a text file.", at.logical());
                return Err(FsError::new(code::NOT_TEXT, m));
            }
            None => None,
        };
        if let Some(b) = &old {
            if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
                let m = format!("{} is UTF-16. Only UTF-8 files are changed.", at.logical());
                return Err(FsError::new(code::NOT_TEXT, m));
            }
            if b.contains(&0) {
                let m = format!("{} is not a text file.", at.logical());
                return Err(FsError::new(code::NOT_TEXT, m));
            }
        }
        // Checked under the same lock as the write, so only a meddle comes
        // between; the second check stands for the one-step replace.
        Self::check(&s, at, &key, opts)?;
        if let Some(e) = Self::meddle_now(&mut s, Moment::Checked) {
            return Err(e);
        }
        Self::check(&s, at, &key, opts)?;
        let old = match s.nodes.get(&key) {
            Some(Node::File(b)) => Some(b.clone()),
            _ => None,
        };
        let mut new = match (old, opts.append) {
            (Some(old), true) => old,
            _ => Vec::new(),
        };
        new.extend_from_slice(text.as_bytes());
        if new.len() > READ_MAX {
            return Err(FsError::new(
                code::TOO_LARGE,
                format!(
                    "{} would be {} bytes; the limit is {}.",
                    at.logical(),
                    thousands(new.len() as u64),
                    thousands(READ_MAX as u64)
                ),
            ));
        }
        if let Some(e) = Self::meddle_now(&mut s, Moment::Staged) {
            return Err(e);
        }
        Self::keep(
            &mut s,
            at,
            by,
            &[&path],
            None,
            (ChangeKind::Write, opts.keep),
        );
        Self::set(&mut s, key.clone(), Node::File(new));
        Self::left(&mut s);
        Ok(Self::version_of(&s, &key).unwrap_or(Version(String::new())))
    }

    pub(super) fn rename_now(
        &self,
        from: &Place,
        to: &Place,
        by: &ChangeId,
        keep: bool,
    ) -> FsResult<()> {
        if from.folder != to.folder {
            return Err(FsError::new(
                code::CROSS_FOLDER,
                "Moves stay inside one linked folder.",
            ));
        }
        let mut s = self.state();
        let (src, dst) = (Self::writable(&s, from)?, Self::writable(&s, to)?);
        if Self::node(&s, &from.folder, &src).is_none() {
            return Err(Self::missing(from));
        }
        // On a case-blind store `dst` reads as `src` when only the letter
        // case changes: that rename is allowed, spelt as asked.
        let case_only = dst == src && to.path != from.path;
        let dst = if case_only { to.path.clone() } else { dst };
        let exists = |s: &State| {
            let there = Self::canon(s, &to.folder, &dst);
            !case_only && Self::node(s, &to.folder, &there).is_some()
        };
        let taken = || {
            FsError::new(
                code::EXISTS,
                format!("Something is already at {}.", to.logical()),
            )
        };
        if exists(&s) {
            return Err(taken());
        }
        Self::holds_no_protected(&s, from, &src)?;
        if under(&dst, &src) && !case_only {
            return Err(FsError::new(
                code::EXISTS,
                "A folder cannot move inside itself.",
            ));
        }
        if let Some(e) = Self::meddle_now(&mut s, Moment::Checked) {
            return Err(e);
        }
        // The move never replaces: what appeared since the check stays.
        if exists(&s) {
            return Err(taken());
        }
        if let Some(e) = Self::meddle_now(&mut s, Moment::Staged) {
            return Err(e);
        }
        Self::keep(
            &mut s,
            from,
            by,
            &[&src, &dst],
            None,
            (ChangeKind::Move, keep),
        );
        let moved: Vec<Key> = s
            .nodes
            .keys()
            .filter(|(f, p)| *f == from.folder && under(p, &src))
            .cloned()
            .collect();
        Self::make_parents(&mut s.nodes, &to.folder, &dst);
        for key in moved {
            if let Some(n) = s.nodes.remove(&key) {
                let rest = &key.1[src.len()..];
                Self::touch(&mut s, &key);
                Self::set(&mut s, (to.folder.clone(), format!("{dst}{rest}")), n);
            }
        }
        Self::left(&mut s);
        Ok(())
    }

    pub(super) fn trash_now(&self, at: &Place, by: &ChangeId, keep: bool) -> FsResult<()> {
        let mut s = self.state();
        let path = Self::writable(&s, at)?;
        if Self::node(&s, &at.folder, &path).is_none() {
            return Err(Self::missing(at));
        }
        Self::holds_no_protected(&s, at, &path)?;
        let name = format!("{}/{}", at.folder, path);
        let how = (ChangeKind::Trash, keep);
        Self::keep(&mut s, at, by, &[&path], Some(name.clone()), how);
        let gone: Vec<Key> = s
            .nodes
            .keys()
            .filter(|(f, p)| *f == at.folder && under(p, &path))
            .cloned()
            .collect();
        for key in gone {
            Self::touch(&mut s, &key);
            s.nodes.remove(&key);
        }
        s.trash.push(name);
        Self::left(&mut s);
        Ok(())
    }
}
