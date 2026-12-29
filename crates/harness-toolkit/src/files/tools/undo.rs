// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `undo_change`: undo a change this session made. `access` picks the
//! change once, from the service's list ([`FileSystem::changes`]): the
//! session's latest at, under or above `path`, or its latest of all when
//! `path` is empty. The call undoes exactly that change, once it finds it
//! still undoable: another undo may have taken it since access.
//! A change that cannot be undone now is refused at access, without
//! asking. An undo cannot itself be undone, so it always asks, once.
//!
//! [`FileSystem::changes`]: super::super::FileSystem::changes

use super::super::text::{clip, Out};
use super::super::{resolve, Change, ChangeKind, ChangeState, FsError, Linked, Place};
use super::{fail, item, text, FilesTool, SHOWN_PATH};
use harness_core::access::{Access, PreviewItem};
use harness_core::kits::files_errors as code;
use harness_core::{Remember, Value};
use harness_tools::{ToolCtx, ToolDone};

/// The changes asked of the service.
pub(super) const ASKED: usize = 32;
/// The paths a `files.nothing_to_undo` message names at most.
const NAMED: usize = 10;

fn under(path: &str, root: &str) -> bool {
    root.is_empty() || path == root || path.starts_with(&format!("{root}/"))
}

/// The change's places in its folder as linked now.
fn places_of(change: &Change, folder: &Linked, cx: &ToolCtx) -> Vec<Place> {
    let place = |p: &String| Place {
        app: cx.app.clone(),
        folder: folder.id.clone(),
        label: folder.label.clone(),
        read_only: folder.read_only,
        path: p.clone(),
    };
    change.paths.iter().map(place).collect()
}

/// What the change did, as "edit of Design/notes.md", each path cut to
/// `max` bytes.
fn named(change: &Change, places: &[Place], max: usize) -> String {
    let path = |i: usize| {
        places
            .get(i)
            .map_or(String::new(), |p| clip(&p.logical(), max))
    };
    match change.what {
        ChangeKind::Write if change.existed.first() == Some(&false) => {
            format!("creation of {}", path(0))
        }
        ChangeKind::Write => format!("edit of {}", path(0)),
        ChangeKind::Move => format!("move of {} to {}", path(0), path(1)),
        ChangeKind::Trash => format!("move of {} to the Trash", path(0)),
    }
}

fn upper(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// `files.nothing_to_undo`, naming up to [`NAMED`] paths this session
/// can undo, whole, within `cap`.
fn nothing(changes: &[Change], linked: &[Linked], within: Option<&Place>, cap: usize) -> FsError {
    let head = match within {
        Some(p) => format!(
            "This chat has no recent change at {} that can be undone.",
            clip(&p.logical(), SHOWN_PATH)
        ),
        None => "This chat has no recent change that can be undone.".to_owned(),
    };
    let mut names: Vec<String> = Vec::new();
    for c in changes.iter().filter(|c| c.state == ChangeState::Undoable) {
        let Some(f) = linked.iter().find(|f| f.id == c.folder) else {
            continue;
        };
        // Where the change left things: a move's new path.
        let Some(path) = c.paths.last() else { continue };
        let name = clip(&format!("{}/{path}", f.label), SHOWN_PATH);
        if !names.contains(&name) && names.len() < NAMED {
            names.push(name);
        }
    }
    let mut out = Out::new(cap);
    out.add(&head, 0);
    let mut sep = " It can undo the latest change at: ";
    for name in &names {
        if !out.add(&format!("{sep}{name}"), 1) {
            break;
        }
        sep = ", ";
    }
    if sep == ", " {
        out.add(".", 0);
    }
    FsError::new(code::NOTHING_TO_UNDO, out.buf)
}

impl FilesTool {
    /// Pick the change to undo and say what undoing it does.
    pub(super) async fn undo_access(
        &self,
        input: &Value,
        cx: &ToolCtx,
    ) -> Result<(Access, Vec<Place>, Change), FsError> {
        let linked = self.fs().linked(&cx.app);
        let asked = text(input, "path").trim();
        let within = match asked {
            "" => None,
            p => Some(resolve(&cx.app, &linked, p)?),
        };
        let changes = self.fs().changes(&cx.app, &cx.session, ASKED).await;
        let found = changes.iter().find(|c| match &within {
            None => true,
            // At or under the path, or a folder the path was in.
            Some(p) => {
                c.folder == p.folder
                    && c.paths
                        .iter()
                        .any(|q| under(q, &p.path) || under(&p.path, q))
            }
        });
        let Some(change) = found else {
            return Err(nothing(&changes, &linked, within.as_ref(), Self::cap(cx)));
        };
        let Some(folder) = linked.iter().find(|f| f.id == change.folder) else {
            return Err(FsError::new(
                code::NOT_LINKED,
                "Permission denied: the folder of that change is not linked now.",
            ));
        };
        let places = places_of(change, folder, cx);
        if places.is_empty() {
            return Err(nothing(&[], &linked, within.as_ref(), Self::cap(cx)));
        }
        if folder.read_only {
            return Err(FsError::new(
                code::READ_ONLY,
                format!("{} is linked for reading only.", folder.label),
            ));
        }
        if let Some(p) = places.iter().find(|p| self.kit.kept(&cx.session, p)) {
            return Err(FsError::new(
                code::PROTECTED,
                format!("{} is not changed by these tools.", p.logical()),
            ));
        }
        let what = named(change, &places, SHOWN_PATH);
        match &change.state {
            ChangeState::Undoable => {}
            ChangeState::Blocked(path) => {
                let at = Place {
                    path: path.clone(),
                    ..places[0].clone()
                };
                return Err(FsError::new(
                    code::CHANGED_SINCE,
                    format!(
                        "The {what} is not undone: a later change touched {}. Undo that one first, if this chat made it and it can be undone.",
                        clip(&at.logical(), SHOWN_PATH)
                    ),
                ));
            }
            ChangeState::NotKept => {
                return Err(FsError::new(
                    code::NOT_UNDOABLE,
                    format!("The {what} was made with nothing kept, so it cannot be undone."),
                ))
            }
            ChangeState::Conflict(path) => {
                let at = Place {
                    path: path.clone(),
                    ..places[0].clone()
                };
                return Err(FsError::new(
                    code::UNDO_CONFLICT,
                    format!(
                        "The {what} is not undone: {} is no longer as that change left it.",
                        clip(&at.logical(), SHOWN_PATH)
                    ),
                ));
            }
        }
        let mut preview = vec![item("Undo", upper(&named(change, &places, usize::MAX)))];
        preview.extend(restores(change, &places));
        let access = Access {
            sensitive: false,
            scope: places[0].scope(),
            preview,
            // There is no redo.
            reversible: false,
            remember: Remember::Once,
            confined: false,
            effects: None,
            also: Vec::new(),
            adds: Vec::new(),
        };
        Ok((access, places, change.clone()))
    }

    /// Undo the change `access` picked, and nothing else.
    pub(super) async fn undo_run(
        &self,
        cx: &ToolCtx,
        places: &[Place],
        change: &Change,
    ) -> ToolDone {
        let cap = Self::cap(cx);
        let what = named(change, places, SHOWN_PATH);
        // Looked up again: another undo may have taken it since access.
        let now = self.fs().changes(&cx.app, &cx.session, usize::MAX).await;
        let now = now.into_iter().find(|c| c.by == change.by);
        let mut done = match now.map(|c| c.state) {
            None => fail(FsError::new(
                code::NOTHING_TO_UNDO,
                clip(&format!("The {what} is already undone."), cap),
            )),
            Some(ChangeState::Blocked(_)) => fail(FsError::new(
                code::CHANGED_SINCE,
                clip(
                    &format!("The {what} is not undone: a later change touched it since."),
                    cap,
                ),
            )),
            Some(ChangeState::Conflict(_)) => fail(FsError::new(
                code::UNDO_CONFLICT,
                clip(
                    &format!(
                        "The {what} is not undone: what it changed is no longer as it left it."
                    ),
                    cap,
                ),
            )),
            Some(ChangeState::NotKept) => fail(FsError::new(
                code::NOT_UNDOABLE,
                clip(&format!("The {what} cannot be undone."), cap),
            )),
            Some(ChangeState::Undoable) => match self.fs().undo(&cx.app, &change.by).await {
                Ok(()) => {
                    let rest = match change.what {
                        ChangeKind::Move => "both paths are as they were before",
                        _ => "it is as it was before",
                    };
                    ToolDone::ok(clip(&format!("Undid the {what}; {rest}."), cap))
                }
                Err(e) => fail(FsError::new(e.code, clip(&e.message, cap))),
            },
        };
        let mut facts = vec![
            ("scope", Value::from(places[0].folder.as_str())),
            ("backend", Value::from("host")),
            ("path", Value::from(places[0].logical())),
        ];
        if done.error.is_none() {
            facts.push(("undid", Value::from(change.by.call.as_str())));
        }
        done.meta = Some(Value::object(facts));
        done
    }
}

/// "Restores" items: each path as it was before, or removed.
fn restores(change: &Change, places: &[Place]) -> Vec<PreviewItem> {
    places
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let how = match change.existed.get(i) {
                Some(false) => "removed (it did not exist)",
                _ => "as it was before",
            };
            item("Restores", format!("{} {how}", p.logical()))
        })
        .collect()
}
