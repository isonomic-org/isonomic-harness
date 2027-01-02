// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Instruction files per turn (MEM-24 to MEM-29) and the person's mark
//! on them (MEM-27). The host loads the linked folders' files at the
//! start of each turn, through the folder's own service, and sends them
//! to the loop, which places what is new or changed. Nested files come
//! from the directories the session's file tools touched.

use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::future::BoxFuture;
use harness_core::notes::FolderNotes;
use harness_core::*;
use harness_toolkit::files::notes::{self as n, MemoryTrust, NotesRules, NotesTrust};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// Where the person's marks are kept: in memory unless the engine sets
/// its own store with [`Host::set_notes_trust`].
pub(crate) struct Trusts(Mutex<Arc<dyn NotesTrust>>);

impl Default for Trusts {
    fn default() -> Self {
        Self(Mutex::new(Arc::new(MemoryTrust::default())))
    }
}

impl Trusts {
    fn get(&self) -> Arc<dyn NotesTrust> {
        lock(&self.0).clone()
    }
}

impl Host {
    /// Keep the person's marks on instruction files in `trust`.
    pub fn set_notes_trust(&self, trust: Arc<dyn NotesTrust>) {
        *lock(&self.0.notes.0) = trust;
    }

    /// Mark the instruction file of `folder` (and `dir` inside it, empty
    /// for the top) as the person's own at `hash`, the hash the session's
    /// window showed. The token must be one for [`Target::TrustNotes`];
    /// the hash must be the file's current one. Otherwise
    /// `MissingUserAction` or `InvalidInput`, and nothing is recorded.
    pub fn trust_instructions(
        &self,
        caller: &Caller,
        session: &SessionId,
        folder: &str,
        dir: &str,
        hash: &str,
        token: &UserActionToken,
    ) -> Fut<'_, ()> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        let (folder, dir, hash, token) = (
            folder.to_owned(),
            dir.to_owned(),
            hash.to_owned(),
            token.clone(),
        );
        Box::pin(async move {
            let slot = me.owned(&caller, &session).await?;
            let target = Target::TrustNotes {
                app: slot.app.clone(),
                folder: folder.clone(),
                dir: dir.clone(),
                hash: hash.clone(),
            };
            if !me
                .deps
                .scopes
                .verify_action(&caller, &token, &session, &target)
            {
                return Err(HostError::MissingUserAction);
            }
            let rules = me.notes_rules(&slot, true);
            let fs = me.files().map(|f| f.fs().clone());
            let fs = fs.ok_or_else(|| HostError::InvalidInput("No folder is linked.".into()))?;
            let trust = me.notes.get();
            let now = n::load_one(&*fs, &slot.app, &folder, &dir, &rules, &*trust).await;
            if now.as_ref().map(|n| n.entry.hash.as_str()) != Some(hash.as_str()) {
                return Err(HostError::InvalidInput(
                    "The notes changed since they were shown.".into(),
                ));
            }
            trust.record(&slot.app, &folder, &dir, Some(&hash)).await;
            Ok(())
        })
    }

    /// Take the person's mark off an instruction file of the caller's app.
    pub fn untrust_instructions(&self, caller: &Caller, folder: &str, dir: &str) -> Fut<'_, ()> {
        let (me, app) = (self.0.clone(), caller.scope.app().cloned());
        let (folder, dir) = (folder.to_owned(), dir.to_owned());
        Box::pin(async move {
            let app = app.ok_or(HostError::Unauthorized)?;
            me.notes.get().record(&app, &folder, &dir, None).await;
            Ok(())
        })
    }
}

impl Inner {
    fn notes_rules(&self, slot: &Slot, top: bool) -> NotesRules {
        let cap = n::notes_cap(self.profile().as_ref());
        NotesRules {
            names: slot.cfg.preset.context.instruction_names.clone(),
            cap: if top { cap } else { cap / 2 },
            read_offered: slot.cfg.tools.iter().any(|t| t.name == "read_file"),
        }
    }

    /// The instruction files as they are now, for the turn about to
    /// start: the top files, then the nested files loaded before and
    /// those the session's file tools touched since. `None` when the
    /// preset places none. The session's change tools also leave every
    /// file of these names alone (MEM-33).
    pub(crate) async fn notes_now(&self, slot: &Slot) -> Option<(Vec<FolderNotes>, Vec<String>)> {
        let files = self.files()?;
        let names = &slot.cfg.preset.context.instruction_names;
        files.protect(&slot.id, names);
        if !slot.cfg.preset.context.instructions {
            return None;
        }
        let fs = files.fs().clone();
        let trust = self.notes.get();
        let rules = self.notes_rules(slot, true);
        let (mut all, more) = n::load(&*fs, &slot.app, &rules, &*trust).await;
        if let Some(last) = all.last_mut().filter(|_| more > 0) {
            last.text.push('\n');
            last.text.push_str(&n::more_folders_line(more));
        }
        let max = n::nested_max(self.profile().as_ref());
        let mut notices = Vec::new();
        if max == 0 {
            return Some((all, notices));
        }
        let mut nested = {
            let lp = lock(&slot.lp);
            Nested::history(lp.events(), max)
        };
        let half = self.notes_rules(slot, false);
        for (folder, dir) in &nested.admitted {
            // A deletion changes the current context but never refunds a slot.
            if let Some(found) = n::load_one(&*fs, &slot.app, folder, dir, &half, &*trust).await {
                all.push(found);
            }
        }
        for (folder, dir) in nested.fresh {
            let count = nested.counts.entry(folder.clone()).or_default();
            let line = more_line(&folder);
            if *count >= max && nested.noticed.contains(&line) {
                continue;
            }
            // The same loader decides eligibility inside and beyond the cap.
            // A blank file, failed read or size warning is not an admission.
            let Some(found) = n::load_one(&*fs, &slot.app, &folder, &dir, &half, &*trust)
                .await
                .filter(|file| file.entry.shown > 0)
            else {
                continue;
            };
            if *count < max {
                all.push(found);
                *count += 1;
            } else if nested.noticed.insert(line.clone()) {
                notices.push(line);
            }
        }
        Some((all, notices))
    }
}

fn more_line(folder: &str) -> String {
    // The log holds the notice itself across restarts. A display heading
    // folds double quotes to apostrophes, so use reversible quoting here.
    format!(
        "(more notes exist deeper in {}; read them with read_file)",
        serde_json::Value::from(folder)
    )
}

#[derive(Default)]
struct Nested {
    admitted: Vec<(String, String)>,
    counts: BTreeMap<String, usize>,
    fresh: Vec<(String, String)>,
    noticed: BTreeSet<String>,
}

impl Nested {
    // The loop's recorded() is the current context. Admissions and notices
    // instead survive every summary and are rebuilt from the whole log.
    fn history(events: &[SessionEvent], max: usize) -> Self {
        let mut out = Self::default();
        let mut keys = BTreeSet::new();
        for e in events {
            let Event::System(s) = &e.event else { continue };
            if s.origin == SystemOrigin::Notice {
                out.noticed.insert(s.text.clone());
            }
            if s.origin != SystemOrigin::Context {
                continue;
            }
            for entry in s.context.iter().flat_map(|c| &c.instructions) {
                if entry.dir.is_empty() || entry.shown == 0 {
                    continue;
                }
                let count = out.counts.entry(entry.folder.clone()).or_default();
                if *count < max && keys.insert(entry.key()) {
                    out.admitted.push(entry.key());
                    *count += 1;
                }
            }
        }
        out.fresh = touched(events);
        out.fresh.retain(|pair| !keys.contains(pair));
        out.fresh.sort_by_key(|(_, dir)| dir.matches('/').count());
        out
    }
}

/// The (folder, directory) pairs the session's file tools touched.
fn touched(events: &[SessionEvent]) -> Vec<(String, String)> {
    let mut calls = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for e in events {
        match &e.event {
            Event::ToolCall(c) => {
                calls.insert(&c.call, c.tool.as_str());
            }
            Event::ToolResult(r) => {
                let tool = calls.remove(&r.call).unwrap_or("");
                for pair in n::touched(tool, &r.outcome, r.meta.as_ref()) {
                    if seen.insert(pair.clone()) {
                        out.push(pair);
                    }
                }
            }
            _ => {}
        }
    }
    out
}
