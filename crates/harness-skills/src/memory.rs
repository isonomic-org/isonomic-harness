// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fake [`SkillStore`]: skills held in memory, for the harness's own
//! tests and fixtures. It keeps the store's rules (a personal skill is off
//! until approved, another app's skills do not exist, only `references/`
//! and `assets/` are read) and passes the contract suite.

use crate::errors;
use crate::store::{file_ok, Root, SkillAt, SkillStore, StoreError, StoreResult, StoredSkill};
use harness_core::future::BoxFuture;
use harness_core::{AppId, Millis};
use std::collections::BTreeMap;
use std::sync::Mutex;

struct Held {
    at: SkillAt,
    /// The app an app skill belongs to.
    owner: Option<AppId>,
    document: String,
    files: BTreeMap<String, String>,
    on: bool,
    approved: bool,
    pinned: bool,
    last_used: Option<Millis>,
}

impl Held {
    fn enabled_for(&self, app: &AppId) -> bool {
        let mine = self.at.root != Root::App || self.owner.as_ref() == Some(app);
        mine && self.on && (self.at.root != Root::Personal || self.approved)
    }

    /// A hash of the content. Not cryptographic: the engine's store has
    /// its own; the fake's only has to change when the content does.
    fn hash(&self) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |text: &str| {
            for b in text.bytes().chain([0xff]) {
                h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        eat(&self.document);
        for (name, text) in &self.files {
            eat(name);
            eat(text);
        }
        format!("{h:016x}")
    }

    fn stored(&self) -> StoredSkill {
        StoredSkill {
            at: self.at.clone(),
            document: self.document.clone(),
            hash: self.hash(),
            pinned: self.pinned,
            last_used: self.last_used,
        }
    }
}

/// Skills in memory.
#[derive(Default)]
pub struct MemorySkills {
    held: Mutex<Vec<Held>>,
}

fn at(root: Root, folder: &str) -> SkillAt {
    SkillAt {
        root,
        folder: folder.to_owned(),
    }
}

impl MemorySkills {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Held>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with<T>(&self, at: &SkillAt, f: impl FnOnce(&mut Held) -> T) -> Option<T> {
        self.lock().iter_mut().find(|h| &h.at == at).map(f)
    }

    /// Put a skill: `document` is its `SKILL.md`. A bundled or app skill
    /// is on; a personal one is off until [`approve`](Self::approve). An
    /// app skill belongs to `owner`. Putting a skill again replaces it and
    /// its files.
    pub fn put(&self, root: Root, owner: Option<&str>, folder: &str, document: &str) {
        let mut held = self.lock();
        let at = at(root, folder);
        held.retain(|h| h.at != at);
        held.push(Held {
            at,
            owner: owner.map(AppId::from),
            document: document.to_owned(),
            files: BTreeMap::new(),
            on: root != Root::Personal,
            approved: false,
            pinned: false,
            last_used: None,
        });
        held.sort_by(|a, b| a.at.cmp(&b.at));
    }

    /// Put a file beside a skill's `SKILL.md`, at any path.
    pub fn put_file(&self, root: Root, folder: &str, path: &str, text: &str) {
        self.with(&at(root, folder), |h| {
            h.files.insert(path.to_owned(), text.to_owned());
        });
    }

    /// Switch a skill on or off.
    pub fn switch(&self, root: Root, folder: &str, on: bool) {
        self.with(&at(root, folder), |h| h.on = on);
    }

    /// The person read and approved a personal skill: it is on.
    pub fn approve(&self, folder: &str) {
        self.with(&at(Root::Personal, folder), |h| {
            h.approved = true;
            h.on = true;
        });
    }

    /// Pin or unpin a skill.
    pub fn pin(&self, root: Root, folder: &str, pinned: bool) {
        self.with(&at(root, folder), |h| h.pinned = pinned);
    }

    fn open<T>(
        &self,
        app: &AppId,
        at: &SkillAt,
        f: impl FnOnce(&mut Held) -> StoreResult<T>,
    ) -> StoreResult<T> {
        let mut held = self.lock();
        match held.iter_mut().find(|h| &h.at == at && h.enabled_for(app)) {
            Some(h) => f(h),
            None => Err(StoreError::new(
                errors::NOT_FOUND,
                "No such skill is enabled.",
            )),
        }
    }
}

impl SkillStore for MemorySkills {
    fn enabled<'a>(&'a self, app: &'a AppId) -> BoxFuture<'a, Vec<StoredSkill>> {
        Box::pin(async move {
            let held = self.lock();
            held.iter()
                .filter(|h| h.enabled_for(app))
                .map(Held::stored)
                .collect()
        })
    }

    fn skill<'a>(&'a self, app: &'a AppId, at: &'a SkillAt) -> BoxFuture<'a, Option<StoredSkill>> {
        Box::pin(async move { self.open(app, at, |h| Ok(h.stored())).ok() })
    }

    fn files<'a>(
        &'a self,
        app: &'a AppId,
        at: &'a SkillAt,
    ) -> BoxFuture<'a, StoreResult<Vec<String>>> {
        Box::pin(async move {
            self.open(app, at, |h| {
                Ok(h.files.keys().filter(|f| file_ok(f)).cloned().collect())
            })
        })
    }

    fn read<'a>(
        &'a self,
        app: &'a AppId,
        at: &'a SkillAt,
        file: &'a str,
    ) -> BoxFuture<'a, StoreResult<String>> {
        Box::pin(async move {
            self.open(app, at, |h| {
                if !file_ok(file) {
                    return Err(StoreError::new(
                        errors::FILE,
                        "Only files under references/ or assets/ can be shown.",
                    ));
                }
                h.files
                    .get(file)
                    .cloned()
                    .ok_or_else(|| StoreError::new(errors::NO_FILE, "The skill has no such file."))
            })
        })
    }

    fn used<'a>(&'a self, app: &'a AppId, at: &'a SkillAt, now: Millis) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let _ = self.open(app, at, |h| {
                h.last_used = Some(now);
                Ok(())
            });
        })
    }

    fn taken<'a>(&'a self, _app: &'a AppId, folder: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let at = at(Root::Personal, folder);
            self.lock().iter().any(|h| h.at == at)
        })
    }

    fn propose<'a>(
        &'a self,
        _app: &'a AppId,
        folder: &'a str,
        document: &'a str,
        _now: Millis,
    ) -> BoxFuture<'a, StoreResult<String>> {
        Box::pin(async move {
            let valid = crate::header::read(document)
                .is_ok_and(|d| d.header.problems(Some(folder)).is_empty());
            if !valid {
                let msg = "The skill does not pass the format's rules.";
                return Err(StoreError::new(errors::INVALID, msg));
            }
            let mut held = self.lock();
            let at = at(Root::Personal, folder);
            if held.iter().any(|h| h.at == at) {
                let msg = format!("A personal skill named {folder} already exists.");
                return Err(StoreError::new(errors::EXISTS, msg));
            }
            let new = Held {
                at,
                owner: None,
                document: document.to_owned(),
                files: BTreeMap::new(),
                on: false,
                approved: false,
                pinned: false,
                last_used: None,
            };
            let hash = new.hash();
            held.push(new);
            held.sort_by(|a, b| a.at.cmp(&b.at));
            Ok(hash)
        })
    }
}
