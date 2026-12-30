// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`MemoryFs`]: the files service fake. It keeps folders in memory and
//! models what the tools rely on a real service for: links per app, checked
//! again at every call; read-only folders; protected names; links on disk,
//! followed only while they stay in the folder; never replacing on a move;
//! a Trash; text detection; a version per place; a search walk with ignore
//! rules and limits; and pre-images, so every change can be undone, unless
//! it was told to keep nothing. Knobs let a test make a folder case-blind,
//! a walk slow or yielding, and a second writer step into a change.
//! It passes [`super::contract`] and [`super::contract::v2`].

use super::contract::v2::{Meddle, Moment};
use super::{ChangeId, ChangeKind, Linked};
use harness_core::{AppId, Millis};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

mod find;
mod ops;
mod search;
mod service;
mod undo;
mod window;

/// A node: a file's bytes, a folder, a link to a path, a file whose size
/// is all there is of it, or something that is not a regular file.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    File(Vec<u8>),
    Dir,
    /// A link on disk: to a path in a folder, or `None` for anywhere
    /// outside every linked folder.
    Link(Option<(String, String)>),
    /// A file of this size with no content to read (for size refusals).
    Hollow(u64),
    /// A device, a pipe or a socket.
    Special,
}

type Key = (String, String);
type Nodes = BTreeMap<Key, Node>;

/// What a change replaced, for its undo: the places it touched as they
/// were, and nothing else in the folder.
struct PreImage {
    app: AppId,
    by: ChangeId,
    folder: String,
    /// The paths the change touched.
    roots: Vec<String>,
    /// What was at and under them.
    nodes: Nodes,
    /// What the change left at and under them.
    after: Nodes,
    /// The parent folders the change had to make.
    made: Vec<String>,
    /// What it put in the Trash.
    trash: Option<String>,
    /// What it did.
    what: ChangeKind,
    /// For each root, whether something was there before.
    existed: Vec<bool>,
    /// What it replaced was kept. A change told to keep nothing keeps its
    /// places only, and its undo is refused.
    kept: bool,
    /// Its session was purged: what was kept is gone, and only the places
    /// stay, so an earlier change on them still waits for it.
    forgotten: bool,
    /// It is an undo kept by `undo_keep`: it never holds back the undo of
    /// an earlier change.
    reverse: bool,
}

/// The walk's limits and its virtual costs.
struct Walk {
    entries: u64,
    seconds: u32,
    cost_ms: u64,
    yield_every: usize,
}

impl Default for Walk {
    fn default() -> Self {
        Walk {
            entries: 50_000,
            seconds: 10,
            cost_ms: 0,
            yield_every: 0,
        }
    }
}

#[derive(Default)]
struct State {
    links: HashMap<AppId, Vec<Linked>>,
    nodes: Nodes,
    trash: Vec<String>,
    irreversible: Vec<String>,
    undo: Vec<PreImage>,
    /// The undos that overwrote a change made outside the engine, each
    /// with what it moved to the Trash.
    overwrote: Vec<(ChangeId, Vec<String>)>,
    clock: i64,
    /// One counter per place, kept when the place is removed.
    versions: HashMap<Key, u64>,
    /// Modification times: when a writer put the file, or put by a test.
    mtimes: HashMap<Key, Millis>,
    /// Folders whose names compare without letter case.
    blind: Vec<String>,
    /// What the next change does at a moment, once.
    meddles: Vec<(Moment, Meddle)>,
    walk: Walk,
    visited: u64,
    dropped: u32,
    opened: Vec<String>,
}

/// Folders in memory.
#[derive(Default)]
pub struct MemoryFs {
    state: Mutex<State>,
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

fn under(path: &str, root: &str) -> bool {
    root.is_empty() || path == root || path.starts_with(&format!("{root}/"))
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

impl MemoryFs {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Link a folder for `app`.
    pub fn link(&self, app: &str, id: &str, label: &str, read_only: bool) {
        self.state()
            .links
            .entry(AppId::from(app))
            .or_default()
            .push(Linked {
                id: id.into(),
                label: label.into(),
                read_only,
            });
    }

    /// Unlink a folder for `app`.
    pub fn unlink(&self, app: &str, id: &str) {
        if let Some(l) = self.state().links.get_mut(&AppId::from(app)) {
            l.retain(|f| f.id != id);
        }
    }

    /// Mark a folder's changes as ones the engine cannot undo.
    pub fn irreversible(&self, folder: &str) {
        self.state().irreversible.push(folder.into());
    }

    /// Put a file, making its parent folders.
    pub fn put(&self, folder: &str, path: &str, text: &str) {
        self.put_bytes(folder, path, text.as_bytes());
    }

    /// Put a file of any bytes, making its parent folders.
    pub fn put_bytes(&self, folder: &str, path: &str, bytes: &[u8]) {
        self.insert(folder, path, Node::File(bytes.to_vec()));
    }

    /// Put a file with its modification time.
    pub fn put_at(&self, folder: &str, path: &str, text: &str, modified: Millis) {
        self.put(folder, path, text);
        let key = (folder.to_owned(), path.to_owned());
        self.state().mtimes.insert(key, modified);
    }

    /// Put an entry with a size and no content, for the size refusals.
    pub fn put_hollow(&self, folder: &str, path: &str, size: u64) {
        self.insert(folder, path, Node::Hollow(size));
    }

    /// Put an entry that is not a regular file (a pipe).
    pub fn special(&self, folder: &str, path: &str) {
        self.insert(folder, path, Node::Special);
    }

    /// Names in `folder` compare without letter case from now on;
    /// listings show the stored spelling.
    pub fn case_blind(&self, folder: &str) {
        self.state().blind.push(folder.into());
    }

    /// Make a folder and its parents.
    pub fn mkdir(&self, folder: &str, path: &str) {
        self.insert(folder, path, Node::Dir);
    }

    /// Put a link at `path`: to `to` in `to_folder`, or, with `None`, to a
    /// place outside every linked folder.
    pub fn symlink(&self, folder: &str, path: &str, to: Option<(&str, &str)>) {
        let to = to.map(|(f, p)| (f.to_owned(), p.to_owned()));
        self.insert(folder, path, Node::Link(to));
    }

    fn insert(&self, folder: &str, path: &str, node: Node) {
        let mut s = self.state();
        Self::set(&mut s, (folder.into(), path.into()), node);
    }

    /// Put a node as a writer does: its parents made, its version moved on.
    fn set(s: &mut State, key: Key, node: Node) {
        Self::make_parents(&mut s.nodes, &key.0, &key.1);
        Self::touch(s, &key);
        // Written now: its time stays when the clock moves on.
        s.mtimes.insert(key.clone(), s.clock.max(0) as u64);
        s.nodes.insert(key, node);
    }

    /// The place's next version.
    fn touch(s: &mut State, key: &Key) {
        *s.versions.entry(key.clone()).or_insert(0) += 1;
    }

    /// A file's text, when it is UTF-8.
    pub fn get(&self, folder: &str, path: &str) -> Option<String> {
        self.bytes(folder, path)
            .and_then(|b| String::from_utf8(b).ok())
    }

    /// A file's bytes.
    pub fn bytes(&self, folder: &str, path: &str) -> Option<Vec<u8>> {
        match self.state().nodes.get(&(folder.into(), path.into())) {
            Some(Node::File(b)) => Some(b.clone()),
            _ => None,
        }
    }

    /// A file's size, hollow or not; `None` when no file is there.
    pub fn size(&self, folder: &str, path: &str) -> Option<u64> {
        match self.state().nodes.get(&(folder.into(), path.into())) {
            Some(Node::File(b)) => Some(b.len() as u64),
            Some(Node::Hollow(n)) => Some(*n),
            _ => None,
        }
    }

    /// The next change's `at` moment does `what`, once.
    pub fn meddle(&self, at: Moment, what: Meddle) {
        self.state().meddles.push((at, what));
    }

    /// The walk stops after `entries` entries or `seconds` seconds.
    pub fn walk_limits(&self, entries: u64, seconds: u32) {
        let mut s = self.state();
        s.walk.entries = entries;
        s.walk.seconds = seconds;
    }

    /// Each visited entry costs this much virtual time.
    pub fn walk_cost_ms(&self, per_entry: u64) {
        self.state().walk.cost_ms = per_entry;
    }

    /// The walk's future is pending once after every `every` entries.
    pub fn walk_yield(&self, every: usize) {
        self.state().walk.yield_every = every;
    }

    /// Entries visited by all walks.
    pub fn visited(&self) -> u64 {
        self.state().visited
    }

    /// Walks dropped before their end.
    pub fn dropped_walks(&self) -> u32 {
        self.state().dropped
    }

    /// Paths (`folder/path`) whose content was read since the last call.
    pub fn opened(&self) -> Vec<String> {
        std::mem::take(&mut self.state().opened)
    }

    /// The undos that overwrote what was changed outside the engine since
    /// their change, oldest first, each with the paths it moved to the
    /// Trash.
    pub fn overwritten(&self) -> Vec<(ChangeId, Vec<String>)> {
        self.state().overwrote.clone()
    }

    /// Every node in a folder, as (path, text or `None` for a folder),
    /// for comparing a folder before and after.
    pub fn snapshot(&self, folder: &str) -> Vec<(String, Option<String>)> {
        self.state()
            .nodes
            .iter()
            .filter(|((f, _), _)| f == folder)
            .map(|((_, p), n)| {
                let body = match n {
                    Node::File(t) => Some(String::from_utf8_lossy(t).into_owned()),
                    _ => None,
                };
                (p.clone(), body)
            })
            .collect()
    }

    /// What was moved to the Trash, as `folder/path`, oldest first.
    pub fn trashed(&self) -> Vec<String> {
        self.state().trash.clone()
    }

    fn make_parents(nodes: &mut Nodes, folder: &str, path: &str) {
        let mut p = parent(path);
        while !p.is_empty() {
            nodes.entry((folder.into(), p.into())).or_insert(Node::Dir);
            p = parent(p);
        }
    }
}
