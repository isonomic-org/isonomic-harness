// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's undo of one file change (rule 20 of the files doc): no
//! model tool calls it, it needs a verified user-action token, and it
//! writes no log event.

use crate::exec::lock;
use crate::host::{Host, Inner};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::future::BoxFuture;
use harness_core::kits::files_errors as code;
use harness_core::*;
use harness_policy::UserActionToken;
use harness_toolkit::files::ChangeId;
use harness_toolkit::FilesKit;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// What an undo did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoReport {
    /// The logical paths put back.
    pub restored: Vec<String>,
    /// Newer content was moved to the Trash (`overwrite` was set).
    pub trashed: bool,
}

impl Inner {
    /// The files kit, when the host has one.
    pub(crate) fn files(&self) -> Option<&FilesKit> {
        self.kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<FilesKit>())
    }
}

fn refused(e: harness_toolkit::files::FsError) -> HostError {
    HostError::Tool {
        code: e.code.into(),
        message: e.message,
    }
}

/// The calls whose changes a successful `undo_change` call of the model
/// undid.
pub(crate) fn undone_by_model(log: &[SessionEvent]) -> impl Iterator<Item = CallId> + '_ {
    log.iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) if r.outcome == ToolOutcome::Ok => r
            .meta
            .as_ref()
            .and_then(|m| m.get("undid"))
            .and_then(Value::as_str)
            .map(CallId::from),
        _ => None,
    })
}

/// The meta of the successful result of `call`, if the log has one.
fn result_meta(log: &[SessionEvent], call: &CallId) -> Option<Value> {
    log.iter().find_map(|e| match &e.event {
        Event::ToolResult(r) if &r.call == call && r.outcome == ToolOutcome::Ok => {
            Some(r.meta.clone().unwrap_or(Value::Null))
        }
        _ => None,
    })
}

impl Host {
    /// Undo the file change made by `call` of `session`, for the person.
    /// Needs a verified user-action token for [`Target::Undo`]. Errors:
    /// `HostError::MissingUserAction` without one; `HostError::Tool {
    /// code, message }` with `files.changed_since`, `files.undo_conflict`
    /// or `files.not_kept`. With `overwrite`, what was changed outside the
    /// engine since goes to the Trash.
    pub fn undo_change<'a>(
        &'a self,
        caller: &'a Caller,
        session: &'a SessionId,
        call: &'a CallId,
        token: &'a UserActionToken,
        overwrite: bool,
    ) -> Fut<'a, UndoReport> {
        let me = self.0.clone();
        Box::pin(async move {
            let slot = me.load(caller, session).await?;
            let target = Target::Undo { call: call.clone() };
            let scopes = &me.deps.scopes;
            if !scopes.verify_action(caller, token, session, &target) {
                return Err(HostError::MissingUserAction);
            }
            let not_kept = || HostError::Tool {
                code: code::NOT_KEPT.into(),
                message: "Nothing was kept for this change.".into(),
            };
            let undone = lock(&me.state)
                .undone
                .contains(&(session.clone(), call.clone()));
            let meta = {
                let lp = lock(&slot.lp);
                // Already undone, by the person or by the model: nothing
                // is left to put back, so it is refused, not reported done.
                if undone || undone_by_model(lp.events()).any(|c| &c == call) {
                    return Err(not_kept());
                }
                result_meta(lp.events(), call).ok_or_else(not_kept)?
            };
            if meta.get("pre_image").is_none() {
                return Err(not_kept());
            }
            let kit = me.files().ok_or_else(not_kept)?;
            let by = ChangeId {
                session: session.clone(),
                call: call.clone(),
            };
            // What an undo without overwrite would refuse: with
            // `overwrite`, that newer content goes to the Trash.
            // The service keeps the change only while it can be undone: one
            // it no longer lists (forgotten, lost over a restart, undone)
            // has nothing to put back.
            let listed = kit.fs().changes(&slot.app, session, usize::MAX).await;
            if !listed.iter().any(|c| c.by == by) {
                return Err(not_kept());
            }
            let check = kit.fs().undo_check(&slot.app, &by).await;
            let conflict = matches!(check, Err(e) if e.code == code::UNDO_CONFLICT);
            let fs = kit.fs();
            fs.undo_with(&slot.app, &by, overwrite)
                .await
                .map_err(refused)?;
            kit.undone(session, &meta);
            lock(&me.state)
                .undone
                .insert((session.clone(), call.clone()));
            let restored = ["path", "to"]
                .iter()
                .filter_map(|k| meta.get(k).and_then(Value::as_str))
                .map(str::to_owned)
                .collect();
            Ok(UndoReport {
                restored,
                trashed: overwrite && conflict,
            })
        })
    }
}
