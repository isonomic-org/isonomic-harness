// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The eight files tools over a [`FileSystem`]. `access` checks the input
//! and resolves each path once, refuses what will be refused before the
//! person is asked, and keeps the places for that session's call, so the
//! run never looks a name up a second time; the service checks them
//! again as it acts. Every result fits the session's cap (invariant 9).

use super::attach;
use super::kinds::{kind_of, Kind};
use super::kit::Shared;
use super::secret::sensitive;
use super::text::clip;
use super::{resolve, Change, ChangeId, FileSystem, FsError, Place};
use harness_core::access::{Access, PreviewItem, Scope, Subjects};
use harness_core::kits::{files_errors as code, KitSpec};
use harness_core::offer::KitMember;
use harness_core::{future::BoxFuture, CallId, Remember, ScopeKind, SessionId, Value};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::VecDeque;
use std::sync::Arc;

/// The default result cap, in bytes, when the capability table gives none.
pub const DEFAULT_CAP: usize = 8 * 1024;
/// The smallest cap the tools work to; a smaller one is raised to it.
pub const MIN_CAP: usize = 1024;
/// The largest file the tools read whole.
pub const READ_MAX: usize = 4 * 1024 * 1024;
/// The largest file the tools read by window.
pub const WINDOW_MAX: u64 = 64 * 1024 * 1024;
/// Resolved calls kept at most for one session; its oldest is dropped
/// first, so one session never drops another's.
const KEPT: usize = 64;
/// Resolved calls kept at most over all sessions.
const KEPT_IN_ALL: usize = 4096;
/// The most of a path a header or a listing line shows.
const SHOWN_PATH: usize = 160;
/// Names a name search asks for at most.
pub const NAMES_LIMIT: usize = 1_000;
/// Lines a content search asks for at most.
pub const HITS_LIMIT: usize = 250;
/// Entries a nested folder of a listing shows at most.
pub const NESTED_MAX: usize = 50;

mod change;
mod docs;
mod find;
mod input;
mod moves;
mod page;
mod run;
mod undo;

pub(crate) use docs::document_page;
use input::{check_fields, flag, text};

type Key = (SessionId, CallId);

/// What `access` resolved for one call: its places, whether its change
/// keeps what it replaces, and for an undo the change it undoes.
pub(crate) type Held = (Key, Vec<Place>, bool, Option<Change>);

/// One files tool.
pub struct FilesTool {
    spec: &'static KitSpec,
    kit: Arc<Shared>,
}

/// The files kit over `fs`, in the specs' order. Kept for one release:
/// use [`FilesKit`](super::FilesKit).
#[deprecated(note = "use FilesKit")]
pub fn files_kit(fs: Arc<dyn FileSystem>) -> Vec<Arc<dyn Tool>> {
    super::FilesKit::new(fs).tools()
}

fn fail(e: FsError) -> ToolDone {
    ToolDone::error(e.code, &e.message)
}

fn item(label: &str, value: impl Into<String>) -> PreviewItem {
    PreviewItem {
        label: label.into(),
        value: value.into(),
    }
}

/// The word a refusal uses for a kind these tools do not change.
fn not_written(at: &Place) -> Option<FsError> {
    let p = clip(&at.logical(), SHOWN_PATH);
    let refuse = |word: &str| {
        FsError::new(
            code::NOT_TEXT,
            format!("{p} is {word}; these tools write text only."),
        )
    };
    match kind_of(at.name()) {
        Kind::Document(_) => Some(refuse("a document")),
        Kind::Image(w) | Kind::Binary(w) => Some(refuse(w)),
        Kind::Notebook => Some(FsError::new(
            code::UNSUPPORTED,
            "Notebooks are read only for now.",
        )),
        Kind::Text | Kind::Json => None,
    }
}

impl FilesTool {
    pub(crate) fn new(spec: &'static KitSpec, kit: Arc<Shared>) -> Self {
        Self { spec, kit }
    }

    fn fs(&self) -> &dyn FileSystem {
        &*self.kit.fs
    }

    fn name(&self) -> &'static str {
        self.spec.name
    }

    fn changes(&self) -> bool {
        !self.spec.core
    }

    fn cap(cx: &ToolCtx) -> usize {
        cx.result_cap.unwrap_or(DEFAULT_CAP).max(MIN_CAP)
    }

    /// Whether a successful result made no change (an edit whose find and
    /// replace are the same).
    fn unchanged(done: &ToolDone) -> bool {
        matches!(done.content.first(), Some(harness_core::Block::Text { text }) if text.starts_with("No change"))
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, VecDeque<Held>> {
        self.kit.held()
    }

    /// Whether the call lists the linked folders themselves.
    fn root(&self, input: &Value) -> bool {
        self.name() == "list_dir" && text(input, "path").trim().is_empty()
    }

    /// Check the input and resolve the call's paths, and what a change may
    /// touch.
    fn places(&self, input: &Value, cx: &ToolCtx) -> Result<Vec<Place>, FsError> {
        check_fields(self.spec, input)?;
        let linked = self.fs().linked(&cx.app);
        let at = |p: &str| resolve(&cx.app, &linked, p);
        let places = match self.name() {
            // Every linked folder, so a read grant on any of them covers
            // the listing of their names.
            "list_dir" if self.root(input) => {
                let mut linked = linked.clone();
                if self.kit.has_attached(&cx.session) {
                    linked.push(attach::linked(&cx.session));
                }
                if linked.is_empty() {
                    return Err(FsError::new(code::NOT_LINKED, "No folders are linked."));
                }
                let place = |f: &super::Linked| Place {
                    app: cx.app.clone(),
                    folder: f.id.clone(),
                    label: f.label.clone(),
                    read_only: f.read_only,
                    path: String::new(),
                };
                linked.iter().map(place).collect()
            }
            "move_path" => {
                let (from, to) = (at(text(input, "from"))?, at(text(input, "to"))?);
                if from.folder != to.folder {
                    return Err(FsError::new(
                        code::CROSS_FOLDER,
                        "Moves stay inside one linked folder.",
                    ));
                }
                vec![from, to]
            }
            _ => vec![at(text(input, "path"))?],
        };
        if self.changes() {
            for p in &places {
                if p.read_only {
                    return Err(FsError::new(
                        code::READ_ONLY,
                        format!("{} is linked for reading only.", p.label),
                    ));
                }
                if self.kit.kept(&cx.session, p) {
                    return Err(FsError::new(
                        code::PROTECTED,
                        format!("{} is not changed by these tools.", p.logical()),
                    ));
                }
            }
        } else if places.iter().any(Place::in_vcs) {
            return Err(FsError::new(
                code::PROTECTED,
                "Version-control metadata is not read by these tools.",
            ));
        }
        if matches!(self.name(), "write_file" | "edit_file") {
            if let Some(e) = not_written(&places[0]) {
                return Err(e);
            }
        }
        Ok(places)
    }

    /// This tool over the session's `Attachments` folder, when the call
    /// names it and the session has attachments: it wins over a linked
    /// folder with that label (rule 1.3 of the files doc).
    fn routed(&self, input: &Value, cx: &ToolCtx) -> Option<FilesTool> {
        let key = if self.name() == "move_path" {
            "from"
        } else {
            "path"
        };
        if !attach::names_it(text(input, key)) {
            return None;
        }
        let kit = self.kit.attached_for(&cx.session, &cx.app)?;
        Some(FilesTool::new(self.spec, kit))
    }

    /// Whether the call's target usually holds secrets. A move or trash
    /// of such a file counts too, at either end: a moved `.env` would
    /// otherwise be read under a name that does not ask.
    fn secret(&self, places: &[Place]) -> bool {
        match self.name() {
            "read_file" | "write_file" | "edit_file" => sensitive(&places[0].path),
            "move_path" | "trash_path" => places.iter().any(|p| sensitive(&p.path)),
            _ => false,
        }
    }

    fn preview(&self, input: &Value, places: &[Place]) -> Vec<PreviewItem> {
        if self.root(input) {
            return vec![item("List", "The linked folders")];
        }
        let path = places[0].logical();
        let mut items = match self.name() {
            "write_file" => {
                let mode = if flag(input, "append") {
                    "Add to the end"
                } else {
                    "Create or replace with"
                };
                vec![item("Path", path), item(mode, text(input, "text"))]
            }
            "edit_file" => {
                let mut v = vec![
                    item("Path", path),
                    item("Find", text(input, "find")),
                    item("Replace with", text(input, "replace")),
                ];
                if flag(input, "all") {
                    v.push(item("Places", "every exact match"));
                }
                v
            }
            "search_files" => {
                let how = match text(input, "in") {
                    "" => "names",
                    other => other,
                };
                vec![
                    item("Path", path),
                    item("Find", text(input, "query")),
                    item("In", how),
                ]
            }
            "move_path" => vec![item("From", path), item("To", places[1].logical())],
            "trash_path" => vec![item("Move to the Trash", path)],
            _ => vec![item("Path", path)],
        };
        if self.secret(places) {
            items.push(item("Note", "This file may hold secrets."));
        }
        items
    }

    /// Facts for the person's view and the audit, never for the model:
    /// the scope, the backend, the path (and where a move went), and for a
    /// change that was made and can be undone, the call that holds its
    /// pre-image (`undone`: it was made, and access found it undoable).
    fn meta(&self, cx: &ToolCtx, places: &[Place], undone: bool) -> Vec<(String, Value)> {
        let at = &places[0];
        let mut facts = vec![
            ("scope", Value::from(at.folder.as_str())),
            ("backend", Value::from("host")),
            ("path", Value::from(at.logical())),
        ];
        if let Some(to) = places.get(1).filter(|_| self.name() == "move_path") {
            facts.push(("to", Value::from(to.logical())));
        }
        if undone {
            facts.push(("pre_image", Value::from(cx.call.as_str())));
        }
        facts.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
    }

    /// Keep what `access` resolved for the call's run; a session's oldest
    /// goes first when it holds too many.
    fn hold(&self, cx: &ToolCtx, places: Vec<Place>, keep: bool, undo: Option<Change>) {
        let key = (cx.session.clone(), cx.call.clone());
        let mut kept = self.kept();
        kept.retain(|(k, _, _, _)| *k != key);
        let mine = kept.iter().filter(|(k, _, _, _)| k.0 == key.0).count();
        if mine >= KEPT {
            if let Some(i) = kept.iter().position(|(k, _, _, _)| k.0 == key.0) {
                kept.remove(i);
            }
        }
        if kept.len() >= KEPT_IN_ALL {
            kept.pop_front();
        }
        kept.push_back((key, places, keep, undo));
    }

    /// Whether the change can be undone at every place it touches.
    fn undoable(&self, places: &[Place]) -> bool {
        places.iter().all(|p| self.fs().reversible_at(p))
    }

    /// The checks a change makes before anyone is asked.
    async fn precheck(&self, input: &Value, cx: &ToolCtx, places: &[Place]) -> Result<(), FsError> {
        match self.name() {
            "write_file" => self.write_check(input, cx, &places[0]).await,
            "edit_file" => self.edit_check(input),
            _ => Ok(()),
        }
    }

    async fn run(&self, input: &Value, cx: &ToolCtx, places: Vec<Place>, keep: bool) -> ToolDone {
        let cap = Self::cap(cx);
        let at = &places[0];
        let by = ChangeId {
            session: cx.session.clone(),
            call: cx.call.clone(),
        };
        let done = match self.name() {
            "list_dir" => self.list(input, cx, at, cap).await,
            "read_file" => self.read(input, cx, at, cap).await,
            "search_files" => self.search(input, at, cap).await,
            "write_file" => self.write(input, cx, at, &by, keep).await,
            "edit_file" => self.edit(input, cx, at, &by, cap, keep).await,
            "move_path" => self.move_to(cx, at, &places[1], &by, keep).await,
            "trash_path" => self.trash(cx, at, &by, keep).await,
            other => Ok(format!("{other} is not a files tool.").into()),
        };
        match done {
            Ok(r) => {
                let mut d = ToolDone::ok(clip(&r.text, cap));
                d.meta = (!r.meta.is_empty()).then(|| Value::object(r.meta));
                d
            }
            Err(e) => fail(FsError::new(e.code, clip(&e.message, cap))),
        }
    }
}

/// What a run gave: the text, and facts for the meta beside the common ones.
pub(super) struct Ran {
    text: String,
    meta: Vec<(&'static str, Value)>,
}

impl From<String> for Ran {
    fn from(text: String) -> Self {
        Self {
            text,
            meta: Vec::new(),
        }
    }
}

impl Tool for FilesTool {
    fn spec(&self) -> harness_core::ToolSpec {
        self.spec.tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(self.spec.member())
    }

    fn offered(&self, app: &harness_core::AppId) -> bool {
        !self.fs().linked(app).is_empty()
    }

    /// The logical path of each place the call touches (both for a move).
    /// A path that does not resolve touches nothing: the call fails at
    /// resolving.
    fn subjects(&self, input: &Value, cx: &ToolCtx) -> Subjects {
        let places = self.places(input, cx).unwrap_or_default();
        Subjects::Listed(places.iter().map(Place::logical).collect())
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            if let Some(tool) = self.routed(input, cx) {
                return match tool.access(input, cx) {
                    Some(access) => access.await,
                    None => Err(fail(FsError::new(
                        code::NOT_LINKED,
                        "No folders are linked.",
                    ))),
                };
            }
            let clipped = |e: FsError| fail(FsError::new(e.code, clip(&e.message, Self::cap(cx))));
            if self.name() == "undo_change" {
                let (access, places, change) =
                    self.undo_access(input, cx).await.map_err(clipped)?;
                self.hold(cx, places, false, Some(change));
                return Ok(access);
            }
            let places = self.places(input, cx).map_err(clipped)?;
            self.precheck(input, cx, &places).await.map_err(clipped)?;
            let first = &places[0];
            // Asked once, before the change: the result says the same.
            let undoable = self.changes() && self.undoable(&places);
            let secret = self.secret(&places);
            let access = Access {
                sensitive: secret,
                scope: Scope {
                    kind: ScopeKind::Folder,
                    id: first.folder.clone(),
                    label: first.label.clone(),
                },
                preview: self.preview(input, &places),
                reversible: !self.changes() || undoable,
                remember: if secret {
                    Remember::Once
                } else {
                    Remember::Session
                },
                confined: false,
                effects: None,
                also: match self.root(input) {
                    true => places[1..].iter().map(Place::scope).collect(),
                    false => Vec::new(),
                },
                adds: Vec::new(),
            };
            self.hold(cx, places, undoable, None);
            Ok(access)
        }))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            if let Some(tool) = self.routed(input, cx) {
                return tool.call(input, cx).await;
            }
            let key = (cx.session.clone(), cx.call.clone());
            let places = {
                let mut kept = self.kept();
                let i = kept.iter().position(|(k, _, _, _)| *k == key);
                i.and_then(|i| kept.remove(i)).map(|(_, p, u, c)| (p, u, c))
            };
            let Some((places, undoable, change)) = places else {
                return ToolOutput::Done(ToolDone::error(
                    "tool.unresolved",
                    "The call ran without its access check.",
                ));
            };
            if places.iter().any(|p| p.app != cx.app) {
                return ToolOutput::Done(ToolDone::error(
                    "tool.unresolved",
                    "The call's places were resolved for another app.",
                ));
            }
            if let Some(change) = change {
                return ToolOutput::Done(self.undo_run(cx, &places, &change).await);
            }
            let kept = places.clone();
            // The call's own answer goes with its change.
            let mut done = self.run(input, cx, places, undoable).await;
            let changed = done.error.is_none() && !Self::unchanged(&done);
            let mut facts = self.meta(cx, &kept, self.changes() && changed && undoable);
            if let Some(Value::Object(more)) = done.meta.take() {
                facts.extend(more);
            }
            done.meta = Some(Value::object(facts));
            ToolOutput::Done(done)
        })
    }
}
