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
    pub(crate) async fn notes_now(&self, slot: &Slot) -> Option<Vec<FolderNotes>> {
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
        let (loaded, touched) = {
            let lp = lock(&slot.lp);
            let events = lp.events();
            let loaded: Vec<(String, String)> = harness_log::notes::recorded(events)
                .into_iter()
                .filter(|e| !e.dir.is_empty())
                .map(|e| e.key())
                .collect();
            (loaded, touched(events))
        };
        let fresh = n::nested_to_load(self.profile().as_ref(), &touched, &loaded);
        let half = self.notes_rules(slot, false);
        for (folder, dir) in loaded.iter().chain(&fresh) {
            if let Some(found) = n::load_one(&*fs, &slot.app, folder, dir, &half, &*trust).await {
                all.push(found);
            }
        }
        Some(all)
    }
}

/// The (folder, directory) pairs the session's file tools touched.
fn touched(events: &[SessionEvent]) -> Vec<(String, String)> {
    let mut calls = std::collections::BTreeMap::new();
    let mut out = Vec::new();
    for e in events {
        match &e.event {
            Event::ToolCall(c) => {
                calls.insert(c.call.clone(), c.tool.clone());
            }
            Event::ToolResult(r) => {
                let tool = calls.get(&r.call).map(String::as_str).unwrap_or("");
                for pair in n::touched(tool, &r.outcome, r.meta.as_ref()) {
                    if !out.contains(&pair) {
                        out.push(pair);
                    }
                }
            }
            _ => {}
        }
    }
    out
}
