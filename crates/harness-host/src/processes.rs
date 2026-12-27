// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's own controls over a session's processes: the list, a
//! stop, the interrupt key, a look at the output, and typing a line. These
//! are not tools: the model never sees them, and what the person types is
//! stored nowhere. The shell and the session's owner only; anyone else gets
//! `NotFound` and the backend is not called.

use crate::host::{Host, Inner, Slot};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::future::BoxFuture;
use harness_core::process::{ProcessStopped, ProcessTyped, StoppedBy};
use harness_core::shell::OUTPUT_KEPT;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_policy::UserActionToken;
use harness_toolkit::shell::clean::clean;
use harness_toolkit::shell::keys::{key_bytes, Key, KeyBytes};
use harness_toolkit::shell::prompt::is_secret_prompt;
use harness_toolkit::shell::{ExecBackend, Process, ShellKit, Typed, Typist};
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The longest line the person may type at once, in characters.
pub const TYPED_MAX: usize = 2_000;

/// The least a look at the output gives, in bytes.
const LOOK_MIN: usize = 1_024;

/// How much of the end of the output says whether it asks for a secret.
const PROMPT_PEEK: usize = 512;

/// One process of a session, for the person's view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessRow {
    /// The id, like `p1`.
    pub id: String,
    /// The command, whole.
    pub command: String,
    /// The label of the folder it started in.
    pub folder: String,
    /// When it started.
    pub started: Millis,
    /// Still running.
    pub running: bool,
    /// It can take input.
    pub takes_input: bool,
    /// It seems to wait for input.
    pub waiting: bool,
    /// Its last line looks like a request for a password.
    pub asks_secret: bool,
    /// Bytes it wrote so far.
    pub bytes: u64,
}

/// A session the caller may act on: the shell, or the app that owns it;
/// any other app is told it does not exist.
async fn open(me: &Arc<Inner>, caller: &Caller, id: &SessionId) -> Result<Arc<Slot>, HostError> {
    me.load(caller, id).await
}

fn kit(me: &Inner) -> Result<&ShellKit, HostError> {
    me.shell().ok_or(HostError::NotFound)
}

fn find(backend: &dyn ExecBackend, id: &SessionId, process: &str) -> Result<Process, HostError> {
    let all = backend.processes(id);
    all.into_iter()
        .find(|p| p.id == process)
        .ok_or(HostError::NotFound)
}

fn failed(e: harness_toolkit::shell::ExecError) -> HostError {
    HostError::InvalidInput(e.message)
}

impl Inner {
    /// The label of a linked folder, else its id.
    fn folder_label(&self, slot: &Slot, folder: &str) -> String {
        let held = self
            .deps
            .grants
            .as_ref()
            .map(|g| g.held(&slot.app, &slot.id));
        let of = |h: &harness_core::access::HeldGrant| {
            h.scope.kind == ScopeKind::Folder && h.scope.id == folder
        };
        held.unwrap_or_default()
            .into_iter()
            .find(|h| of(h))
            .map_or_else(|| folder.to_owned(), |h| h.scope.label)
    }
}

impl Host {
    /// What the session has running, oldest first, with ended processes
    /// nobody read. The shell and the session's owner only.
    pub fn processes(&self, caller: &Caller, session: &SessionId) -> Fut<'_, Vec<ProcessRow>> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), session.clone());
        Box::pin(async move {
            let slot = open(&me, &caller, &id).await?;
            let Some(kit) = me.shell() else {
                return Ok(Vec::new());
            };
            let backend = kit.backend();
            let rows = backend.processes(&id).into_iter().map(|p| {
                // A look for the list is not activity: it keeps nothing alive.
                let tail = clean(&backend.glance(&id, &p.id, PROMPT_PEEK));
                let last = tail.lines().rev().find(|l| !l.trim().is_empty());
                ProcessRow {
                    folder: me.folder_label(&slot, &p.folder),
                    asks_secret: p.running && last.is_some_and(is_secret_prompt),
                    id: p.id,
                    command: p.command,
                    started: p.started,
                    running: p.running,
                    takes_input: p.takes_input,
                    waiting: p.waiting,
                    bytes: p.bytes,
                }
            });
            Ok(rows.collect())
        })
    }

    /// Stop one process and its tree, as `process_stop` does, and record
    /// `process.stopped`. A process that had already ended gives `Ok` and
    /// no event. An unknown id is `HostError::NotFound`.
    pub fn stop_process(&self, caller: &Caller, session: &SessionId, process: &str) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), session.clone());
        let process = process.to_owned();
        Box::pin(async move {
            let slot = open(&me, &caller, &id).await?;
            let kit = kit(&me)?;
            let p = find(kit.backend().as_ref(), &id, &process)?;
            if !p.running {
                // Read to its end, so it leaves the list.
                kit.backend().read(&id, &process).await.map_err(failed)?;
                return Ok(());
            }
            kit.backend().stop(&id, &process).await.map_err(failed)?;
            // Only a stop that worked is the person's: one that failed
            // leaves the process listed and running.
            kit.stopped(&id, &process);
            let notice = Event::ProcessStopped(ProcessStopped {
                process,
                by: StoppedBy::Person,
            });
            me.apply(&slot, LoopInput::Notice(notice)).await;
            Ok(())
        })
    }

    /// Send the interrupt key to a process that takes input. No event.
    /// `HostError::InvalidInput` when it takes none.
    pub fn interrupt_process(
        &self,
        caller: &Caller,
        session: &SessionId,
        process: &str,
    ) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), session.clone());
        let process = process.to_owned();
        Box::pin(async move {
            open(&me, &caller, &id).await?;
            let backend = kit(&me)?.backend();
            let p = find(backend.as_ref(), &id, &process)?;
            if !p.running || !p.takes_input {
                return Err(HostError::InvalidInput(format!(
                    "{process} takes no input."
                )));
            }
            let typed = Typed::Interrupt;
            backend
                .write(&id, &process, &typed, Typist::Person)
                .await
                .map_err(failed)
        })
    }

    /// The end of what the process wrote, cleaned, at most `max_bytes`
    /// (brought into 1,024 to 262,144). Moves no cursor, writes no event.
    pub fn read_process(
        &self,
        caller: &Caller,
        session: &SessionId,
        process: &str,
        max_bytes: usize,
    ) -> Fut<'_, String> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), session.clone());
        let process = process.to_owned();
        Box::pin(async move {
            open(&me, &caller, &id).await?;
            let backend = kit(&me)?.backend();
            find(backend.as_ref(), &id, &process)?;
            let max = max_bytes.clamp(LOOK_MIN, OUTPUT_KEPT);
            Ok(clean(&backend.peek(&id, &process, max)))
        })
    }

    /// Type `text` and Enter into a process for the person. Needs a
    /// user-action token bound to this session and process, else
    /// `HostError::MissingUserAction` and nothing is written. Records
    /// `process.typed` with the length; the text is stored nowhere.
    /// `text` is at most 2,000 characters and holds no hidden character,
    /// else `HostError::InvalidInput`.
    pub fn type_to_process<'a>(
        &'a self,
        caller: &'a Caller,
        session: &'a SessionId,
        process: &'a str,
        text: &'a str,
        token: &'a UserActionToken,
    ) -> Fut<'a, ()> {
        let me = self.0.clone();
        Box::pin(async move {
            let slot = open(&me, caller, session).await?;
            let chars = text.chars().count();
            if chars == 0 || chars > TYPED_MAX {
                let m = format!("Type 1 to {TYPED_MAX} characters.");
                return Err(HostError::InvalidInput(m));
            }
            if let Some((at, c)) = harness_core::safe::first_hidden(text) {
                let m = format!(
                    "The text holds a hidden character U+{:04X} at {at}.",
                    c as u32
                );
                return Err(HostError::InvalidInput(m));
            }
            let target = Target::ProcessInput {
                process: process.to_owned(),
            };
            if !me
                .deps
                .scopes
                .verify_action(caller, token, session, &target)
            {
                return Err(HostError::MissingUserAction);
            }
            let backend = kit(&me)?.backend();
            let p = find(backend.as_ref(), session, process)?;
            if !p.running || !p.takes_input {
                return Err(HostError::InvalidInput(format!(
                    "{process} takes no input."
                )));
            }
            let mut bytes = text.as_bytes().to_vec();
            if let KeyBytes::Bytes(enter) = key_bytes(Key::Enter, p.terminal) {
                bytes.extend_from_slice(enter);
            }
            let typed = Typed::Bytes(bytes);
            backend
                .write(session, process, &typed, Typist::Person)
                .await
                .map_err(failed)?;
            let notice = Event::ProcessTyped(ProcessTyped {
                process: process.to_owned(),
                chars: u32::try_from(chars).unwrap_or(u32::MAX),
            });
            me.apply(&slot, LoopInput::Notice(notice)).await;
            Ok(())
        })
    }
}
