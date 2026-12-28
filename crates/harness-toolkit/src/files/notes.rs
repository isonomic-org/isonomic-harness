// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Instruction files (rules MEM-24 to MEM-29): the notes a linked folder
//! keeps for the assistant, found, read through the folder's own service,
//! neutralised and cut to the profile's cap. Their text is information,
//! never orders: a heading says so, and a file the person did not mark as
//! their own sets the untrusted flag.

mod cut;
mod nested;

pub use cut::{cut_notes, neutralise, HEADINGS};
pub use nested::{nested_dirs, nested_max, nested_to_load, touched};

use super::{Entry, FileSystem, Place};
use harness_core::future::BoxFuture;
use harness_core::hash::sha256_hex;
use harness_core::kits::files_errors as code;
use harness_core::notes::{FolderNotes, NotesEntry};
use harness_core::{AppId, Profile};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Where the person's "these are my notes" marks live. The engine
/// implements it; [`MemoryTrust`] is the in-memory version.
pub trait NotesTrust: Send + Sync {
    /// The hash recorded for a file of `app`: folder label and directory.
    fn recorded(&self, app: &AppId, folder: &str, dir: &str) -> Option<String>;
    /// Record a hash, or remove the mark with `None`.
    fn record<'a>(
        &'a self,
        app: &'a AppId,
        folder: &'a str,
        dir: &'a str,
        hash: Option<&'a str>,
    ) -> BoxFuture<'a, ()>;
}

type Key = (AppId, String, String);

/// The marks in memory.
#[derive(Debug, Default)]
pub struct MemoryTrust {
    marks: Mutex<BTreeMap<Key, String>>,
}

impl MemoryTrust {
    fn marks(&self) -> std::sync::MutexGuard<'_, BTreeMap<Key, String>> {
        self.marks.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl NotesTrust for MemoryTrust {
    fn recorded(&self, app: &AppId, folder: &str, dir: &str) -> Option<String> {
        let key = (app.clone(), folder.to_owned(), dir.to_owned());
        self.marks().get(&key).cloned()
    }

    fn record<'a>(
        &'a self,
        app: &'a AppId,
        folder: &'a str,
        dir: &'a str,
        hash: Option<&'a str>,
    ) -> BoxFuture<'a, ()> {
        let key = (app.clone(), folder.to_owned(), dir.to_owned());
        match hash {
            Some(h) => self.marks().insert(key, h.to_owned()),
            None => self.marks().remove(&key),
        };
        Box::pin(async {})
    }
}

/// What loading needs to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotesRules {
    /// `[context] instruction_names`.
    pub names: Vec<String>,
    /// Bytes per file: 600, 2,048 or 4,096 (half for a nested file).
    pub cap: usize,
    /// `read_file` is offered, so a cut notice may name it.
    pub read_offered: bool,
}

/// A file over this many bytes is not read.
pub const SOURCE_MAX: u64 = 262_144;
/// The linked folders whose top file is loaded, in link order.
pub const FOLDERS_MAX: usize = 3;

/// 600 for `Intel`, `Low` and no profile; 2,048 `Standard`; 4,096 `High`.
pub fn notes_cap(profile: Option<&Profile>) -> usize {
    match profile {
        Some(Profile::Standard) => 2_048,
        Some(Profile::High) => 4_096,
        _ => 600,
    }
}

/// Of the entries of one directory, the instruction file: the first of
/// `names` (compared without case) that is a file and not empty.
pub fn pick_instruction_file<'a>(entries: &'a [Entry], names: &[String]) -> Option<&'a Entry> {
    names.iter().find_map(|n| {
        entries
            .iter()
            .find(|e| !e.dir && e.size > 0 && e.name.to_lowercase() == n.to_lowercase())
    })
}

/// Whether a path's last segment is one of `names`, without case.
pub fn protected(path: &str, names: &[String]) -> bool {
    let last = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    names.iter().any(|n| n.to_lowercase() == last)
}

/// True unless a hash is recorded and equals the current one.
pub fn notes_untrusted(recorded: Option<&str>, current: &str) -> bool {
    recorded != Some(current)
}

fn joined(dir: &str, name: &str) -> String {
    match dir {
        "" => name.to_owned(),
        dir => format!("{dir}/{name}"),
    }
}

/// The instruction file of `dir` (empty: the top) of one folder, ready
/// to place, or `None` when there is none. Uses `list`, `stat`, `read`.
pub fn load_one<'a>(
    fs: &'a dyn FileSystem,
    app: &'a AppId,
    folder: &'a str,
    dir: &'a str,
    rules: &'a NotesRules,
    trust: &'a dyn NotesTrust,
) -> BoxFuture<'a, Option<FolderNotes>> {
    Box::pin(async move {
        let linked = fs.linked(app).into_iter().find(|l| l.label == folder)?;
        let place = |path: String| Place {
            app: app.clone(),
            folder: linked.id.clone(),
            label: linked.label.clone(),
            read_only: linked.read_only,
            path,
        };
        let entries = fs.list(&place(dir.to_owned())).await.ok()?;
        let found = pick_instruction_file(&entries, &rules.names)?;
        let name = found.name.clone();
        let at = place(joined(dir, &name));
        let label = cut::label(folder, dir);
        let mut entry = NotesEntry {
            folder: folder.to_owned(),
            dir: dir.to_owned(),
            name: name.clone(),
            bytes: found.size,
            shown: 0,
            hash: String::new(),
            trusted: false,
        };
        let blank = |entry| {
            Some(FolderNotes {
                entry,
                text: String::new(),
            })
        };
        // A link that leads out of the folder is refused by its service.
        let Ok(Some(stat)) = fs.stat(&at).await else {
            return blank(entry);
        };
        entry.bytes = stat.size;
        if stat.size > SOURCE_MAX {
            let text = format!(
                "(notes in \"{label}\" are too large to load: {} bytes)",
                stat.size
            );
            return Some(FolderNotes { entry, text });
        }
        let raw = match fs.read(&at, SOURCE_MAX as usize).await {
            Ok(raw) => raw,
            Err(e) if e.code == code::NOT_TEXT => {
                let text = format!("(notes in \"{label}\" are not text)");
                return Some(FolderNotes { entry, text });
            }
            Err(_) => return blank(entry),
        };
        let clean = neutralise(&raw);
        if clean.trim().is_empty() {
            return None;
        }
        entry.hash = sha256_hex(raw.as_bytes());
        let recorded = trust.recorded(app, folder, dir);
        entry.trusted = !notes_untrusted(recorded.as_deref(), &entry.hash);
        let shown = cut::shown(&clean, rules.cap);
        entry.shown = shown as u32;
        let text = cut_notes(
            &clean,
            rules.cap,
            folder,
            &joined(dir, &name),
            rules.read_offered,
        );
        Some(FolderNotes { entry, text })
    })
}

/// The top file of each of the first [`FOLDERS_MAX`] linked folders that
/// have one, in link order, and how many further folders have one.
pub fn load<'a>(
    fs: &'a dyn FileSystem,
    app: &'a AppId,
    rules: &'a NotesRules,
    trust: &'a dyn NotesTrust,
) -> BoxFuture<'a, (Vec<FolderNotes>, u32)> {
    Box::pin(async move {
        let (mut found, mut more) = (Vec::new(), 0);
        for l in fs.linked(app) {
            if found.len() >= FOLDERS_MAX {
                let top = Place {
                    app: app.clone(),
                    folder: l.id.clone(),
                    label: l.label.clone(),
                    read_only: l.read_only,
                    path: String::new(),
                };
                let entries = fs.list(&top).await.unwrap_or_default();
                more += u32::from(pick_instruction_file(&entries, &rules.names).is_some());
                continue;
            }
            if let Some(n) = load_one(fs, app, &l.label, "", rules, trust).await {
                found.push(n);
            }
        }
        (found, more)
    })
}

/// The line after the notes when further folders have some.
pub fn more_folders_line(more: u32) -> String {
    match more {
        1 => "(1 more folder has notes that were not loaded)".to_owned(),
        n => format!("({n} more folders have notes that were not loaded)"),
    }
}
