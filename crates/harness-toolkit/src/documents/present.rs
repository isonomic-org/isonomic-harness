// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `present_files`: every path resolved and looked at before any is
//! accepted; the cards are drawn from the result's meta. Nothing is read
//! or copied.

use super::ledger::{Ledger, PRESENT_A_TURN};
use super::DocError;
use crate::files::kinds::extension;
use crate::files::{FileSystem, Place};
use crate::placed::{field, folder_access, resolve_in};
use harness_core::access::{Access, PreviewItem, Subjects};
use harness_core::attach::size_text;
use harness_core::future::BoxFuture;
use harness_core::kits::files_errors;
use harness_core::kits::{documents_errors as code, DOCUMENTS_SPECS};
use harness_core::offer::KitMember;
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The paths one call may present.
const PATHS_A_CALL: usize = 8;
/// The longest note, in characters.
const NOTE_MAX: usize = 200;

/// Media types by extension; anything else is `application/octet-stream`.
const MEDIA_TYPES: &[(&str, &str)] = &[
    ("pdf", "application/pdf"),
    ("md", "text/markdown"),
    ("txt", "text/plain"),
    ("csv", "text/csv"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("json", "application/json"),
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("zip", "application/zip"),
    ("rtf", "application/rtf"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("odp", "application/vnd.oasis.opendocument.presentation"),
];

fn media_type(name: &str) -> &'static str {
    let ext = extension(name).unwrap_or_default();
    let found = MEDIA_TYPES.iter().find(|(e, _)| *e == ext);
    found.map_or("application/octet-stream", |(_, t)| t)
}

/// Split the `paths` field into 1 to 8 distinct paths; blank lines are
/// dropped and a repeated path counts once.
pub fn split_paths(paths: &str) -> Result<Vec<&str>, DocError> {
    let mut out: Vec<&str> = Vec::new();
    for p in paths.split('\n').map(str::trim).filter(|p| !p.is_empty()) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    match out.len() {
        1..=PATHS_A_CALL => Ok(out),
        n => Err(DocError::new(
            code::TOO_MANY,
            format!("give 1 to {PATHS_A_CALL} paths; got {n}"),
        )),
    }
}

/// The note, trimmed and on one line, within its limit.
fn note(input: &Value) -> Result<Option<String>, DocError> {
    let text = field(input, "note").replace(['\r', '\n'], " ");
    let count = text.chars().count();
    if count > NOTE_MAX {
        let m = format!("note is {count} characters; the limit is {NOTE_MAX}");
        return Err(DocError::new(code::BAD_INPUT, m));
    }
    Ok((!text.is_empty()).then_some(text))
}

/// One file accepted.
struct Shown {
    path: String,
    bytes: u64,
}

/// `present_files`.
pub(super) struct PresentTool {
    fs: Arc<dyn FileSystem>,
    ledger: Arc<Ledger>,
}

fn nothing(code: &'static str, message: &str) -> DocError {
    let m = message.trim_end_matches('.');
    DocError::new(code, format!("{m}; nothing was presented"))
}

impl PresentTool {
    pub(super) fn new(fs: Arc<dyn FileSystem>, ledger: Arc<Ledger>) -> Self {
        Self { fs, ledger }
    }

    /// The places named, resolved; the first that fails refuses the call.
    /// All must be in one linked folder, the one the grant is judged on.
    fn places(&self, input: &Value, cx: &ToolCtx) -> Result<Vec<Place>, DocError> {
        let paths = split_paths(field(input, "paths"))?;
        let resolve =
            |p: &str| resolve_in(&*self.fs, cx, p).map_err(|e| nothing(e.code, &e.message));
        let places: Vec<Place> = paths.into_iter().map(resolve).collect::<Result<_, _>>()?;
        if let Some(other) = places.iter().find(|p| p.folder != places[0].folder) {
            let m = format!(
                "{} and {} are in two linked folders",
                places[0].logical(),
                other.logical()
            );
            return Err(nothing(files_errors::CROSS_FOLDER, &m));
        }
        Ok(places)
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> Result<ToolDone, DocError> {
        let note = note(input)?;
        let places = self.places(input, cx)?;
        let mut shown = Vec::new();
        for at in &places {
            let path = at.logical();
            let entry = match self.fs.stat(at).await {
                Ok(Some(e)) => e,
                Ok(None) => {
                    let m = format!("Nothing is at {path}");
                    return Err(nothing(files_errors::NOT_FOUND, &m));
                }
                Err(e) => return Err(nothing(e.code, &e.message)),
            };
            if entry.dir {
                return Err(nothing(code::NOT_FILE, &format!("{path} is a folder")));
            }
            shown.push(Shown {
                path,
                bytes: entry.size,
            });
        }
        if !self.ledger.present(&cx.session, &cx.turn, shown.len()) {
            let m = format!("this turn already presented {PRESENT_A_TURN} files");
            return Err(DocError::new(code::TOO_MANY, m));
        }
        Ok(result(&shown, note))
    }
}

fn result(shown: &[Shown], note: Option<String>) -> ToolDone {
    let line = |s: &Shown| format!("{} ({})", s.path, size_text(s.bytes));
    let text = match shown {
        [one] => format!("Presented {}", line(one)),
        many => {
            let lines: Vec<String> = many.iter().map(line).collect();
            format!("Presented {} files:\n{}", many.len(), lines.join("\n"))
        }
    };
    let cards = shown.iter().map(|s| {
        Value::object([
            ("path", Value::from(s.path.as_str())),
            ("bytes", Value::from(s.bytes)),
            ("media_type", Value::from(media_type(&s.path))),
        ])
    });
    let mut meta = vec![("presented", Value::Array(cards.collect()))];
    if let Some(n) = note {
        meta.push(("note", Value::from(n.as_str())));
    }
    let mut done = ToolDone::ok(text);
    done.meta = Some(Value::object(meta));
    done
}

impl Tool for PresentTool {
    fn spec(&self) -> ToolSpec {
        DOCUMENTS_SPECS[0].tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(DOCUMENTS_SPECS[0].member())
    }

    fn subjects(&self, input: &Value, cx: &ToolCtx) -> Subjects {
        let places = self.places(input, cx).unwrap_or_default();
        Subjects::Listed(places.iter().map(Place::logical).collect())
    }

    /// The one folder all paths share is the scope; every path is a line.
    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            let places = self.places(input, cx).map_err(refused)?;
            let preview = places
                .iter()
                .map(|p| PreviewItem::new("File", &p.logical()))
                .collect();
            Ok(folder_access(&places[0], preview, true))
        }))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let done = self.run(input, cx).await.unwrap_or_else(refused);
            ToolOutput::Done(done)
        })
    }
}

fn refused(e: DocError) -> ToolDone {
    ToolDone::error(e.code, &e.message)
}
