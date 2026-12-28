// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `doc_convert`: the checks in the order of `docs/kits-documents.md`,
//! then a new file beside the source, named so it never replaces one.

use super::{Converted, DocError, DocumentConverter};
use crate::files::kinds::extension;
use crate::files::{ChangeId, FileSystem, Place};
use crate::placed::{field, folder_access, resolve_in, writable};
use harness_core::access::{Access, PreviewItem, Subjects};
use harness_core::attach::size_text;
use harness_core::clock::Clock;
use harness_core::future::BoxFuture;
use harness_core::kits::documents::allowed_targets;
use harness_core::kits::{documents_errors as code, files_errors, DOCUMENTS_SPECS};
use harness_core::offer::KitMember;
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The largest source, in bytes.
const SOURCE_MAX: u64 = 50 << 20;
/// How long a conversion may take.
const LIMIT_MS: u64 = 120_000;
/// The longest reason of a failed conversion shown, in characters.
const REASON_MAX: usize = 200;

/// The first free name beside `source` with the new extension:
/// `a.pdf`, then `a 2.pdf` to `a 99.pdf`. `existing` holds the names (or
/// paths) already in the source's folder; names compare without ASCII
/// case. `None` when all are taken.
pub fn next_free_name(source: &str, format: &str, existing: &[String]) -> Option<String> {
    let (dir, base) = match source.rsplit_once('/') {
        Some((d, b)) => (format!("{d}/"), b),
        None => (String::new(), source),
    };
    let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
    let taken = |name: &str| {
        let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_ascii_lowercase();
        existing
            .iter()
            .any(|e| base(e) == name.to_ascii_lowercase())
    };
    let names = std::iter::once(format!("{stem}.{format}"))
        .chain((2..=99).map(|n| format!("{stem} {n}.{format}")));
    let mut free = names.filter(|n| !taken(n));
    free.next().map(|n| format!("{dir}{n}"))
}

/// `doc_convert`.
pub(super) struct ConvertTool {
    fs: Arc<dyn FileSystem>,
    converter: Option<Arc<dyn DocumentConverter>>,
    clock: Arc<dyn Clock>,
}

/// The source and the format asked for, checked against the family table.
struct Pair {
    from: Place,
    format: String,
}

fn refused(e: DocError) -> ToolDone {
    ToolDone::error(e.code, &e.message)
}

/// The place `path` (inside the same folder) names.
fn beside(at: &Place, path: String) -> Place {
    Place { path, ..at.clone() }
}

/// The folder a place is in.
fn parent(at: &Place) -> Place {
    let dir = at.path.rsplit_once('/').map_or("", |(d, _)| d);
    beside(at, dir.to_owned())
}

impl ConvertTool {
    pub(super) fn new(
        fs: Arc<dyn FileSystem>,
        converter: Option<Arc<dyn DocumentConverter>>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            fs,
            converter,
            clock,
        }
    }

    /// The path resolved and the pair allowed.
    fn pair(&self, input: &Value, cx: &ToolCtx) -> Result<Pair, DocError> {
        let from = resolve_in(&*self.fs, cx, field(input, "path"))
            .map_err(|e| DocError::new(e.code, e.message))?;
        let format = field(input, "to")
            .trim_start_matches('.')
            .to_ascii_lowercase();
        let ext = extension(from.name()).unwrap_or_default();
        let targets = allowed_targets(from.name())
            .map_err(|c| DocError::new(c, format!("a {} cannot be converted", or_file(&ext))))?;
        if format == ext || !targets.contains(&format.as_str()) {
            let m = format!(
                "a {ext} file converts to {}; not {format}",
                targets.join(", ")
            );
            return Err(DocError::new(code::BAD_PAIR, m));
        }
        // The new file's folder and first name, as `write_file` checks them.
        let first = next_free_name(&from.path, &format, &[]).unwrap_or_default();
        writable(&beside(&from, first)).map_err(|e| DocError::new(e.code, e.message))?;
        Ok(Pair { from, format })
    }

    /// The sheet to convert, for a csv target.
    async fn sheet(
        &self,
        c: &dyn DocumentConverter,
        p: &Pair,
        asked: &str,
    ) -> Result<Option<String>, DocError> {
        if p.format != "csv" {
            return match asked {
                "" => Ok(None),
                _ => Err(DocError::new(code::BAD_INPUT, "sheet is only for csv")),
            };
        }
        let sheets = c.sheets(&p.from).await?;
        let listed = sheets.join(", ");
        match (asked, sheets.as_slice()) {
            ("", [one]) => Ok(Some(one.clone())),
            ("", []) => Ok(None),
            ("", many) => {
                let name = p.from.name();
                let m = format!("{name} has {} sheets; name one: {listed}", many.len());
                Err(DocError::new(code::SHEET_NEEDED, m))
            }
            (s, all) if all.iter().any(|n| n == s) => Ok(Some(s.to_owned())),
            _ => Err(DocError::new(code::NO_SHEET, format!("sheets: {listed}"))),
        }
    }

    /// The new file's place: the first free name in the source's folder.
    async fn target(&self, p: &Pair) -> Result<Place, DocError> {
        let listed = self.fs.list(&parent(&p.from)).await;
        let names: Vec<String> = listed
            .map_err(|e| DocError::new(e.code, e.message))?
            .into_iter()
            .map(|e| e.name)
            .collect();
        match next_free_name(&p.from.path, &p.format, &names) {
            Some(path) => Ok(beside(&p.from, path)),
            None => {
                let first = next_free_name(&p.from.path, &p.format, &[]).unwrap_or_default();
                let last = beside(
                    &p.from,
                    first.replace(&format!(".{}", p.format), &format!(" 99.{}", p.format)),
                );
                let first = beside(&p.from, first).logical();
                let m = format!("{first} to {} all exist", last.logical());
                Err(DocError::new(code::NO_NAME, m))
            }
        }
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> Result<ToolDone, DocError> {
        let p = self.pair(input, cx)?;
        let source = p.from.logical();
        let entry = match self.fs.stat(&p.from).await {
            Ok(Some(e)) if !e.dir => e,
            Ok(_) => {
                let m = format!("Nothing is at {source}.");
                return Err(DocError::new(files_errors::NOT_FOUND, m));
            }
            Err(e) => return Err(DocError::new(e.code, e.message)),
        };
        if entry.size > SOURCE_MAX {
            let m = format!(
                "{source} is {}; the limit is {}",
                size_text(entry.size),
                size_text(SOURCE_MAX)
            );
            return Err(DocError::new(code::TOO_LARGE, m));
        }
        let Some(c) = self.converter.as_ref().filter(|c| c.available()) else {
            let m = "no document converter on this device";
            return Err(DocError::new(code::NO_WORKER, m));
        };
        let sheet = self.sheet(&**c, &p, field(input, "sheet")).await?;
        let to = self.target(&p).await?;
        let by = ChangeId {
            session: cx.session.clone(),
            call: cx.call.clone(),
        };
        let began = self.clock.now_ms();
        let made = c
            .convert(&p.from, &to, &p.format, sheet.as_deref(), &by)
            .await;
        let late = self.clock.now_ms().saturating_sub(began) >= LIMIT_MS;
        let made = made.map_err(|e| self.failed(&source, e, late))?;
        let mut done = ToolDone::ok(wrote(&to, &made));
        let version = self.fs.version(&to).await.ok().flatten();
        let mut meta = vec![("created", Value::Bool(true))];
        if let Some(v) = version {
            meta.insert(0, ("version", Value::from(v.as_str())));
        }
        done.meta = Some(Value::object(meta));
        Ok(done)
    }

    /// A converter's refusal as the model reads it.
    fn failed(&self, source: &str, e: DocError, late: bool) -> DocError {
        if late || e.code == code::TIMEOUT {
            let m = format!(
                "conversion stopped after {} s; nothing was written",
                LIMIT_MS / 1000
            );
            return DocError::new(code::TIMEOUT, m);
        }
        if e.code != code::FAILED {
            return e;
        }
        let reason: String = e.message.chars().take(REASON_MAX).collect();
        let m = format!("{source} could not be converted: {reason}");
        DocError::new(code::FAILED, m)
    }
}

/// `pdf`, or `file without an extension`.
fn or_file(ext: &str) -> &str {
    match ext {
        "" => "file without an extension",
        e => e,
    }
}

/// `Wrote Design/notes.pdf (2 KB, 3 pages)`, and the replaced fonts.
fn wrote(to: &Place, made: &Converted) -> String {
    let size = size_text(made.bytes);
    let mut text = match made.pages {
        Some(1) => format!("Wrote {} ({size}, 1 page)", to.logical()),
        Some(n) => format!("Wrote {} ({size}, {n} pages)", to.logical()),
        None => format!("Wrote {} ({size})", to.logical()),
    };
    if !made.fonts_replaced.is_empty() {
        text.push_str("\nfonts replaced: ");
        text.push_str(&made.fonts_replaced.join(", "));
    }
    text
}

impl Tool for ConvertTool {
    fn spec(&self) -> ToolSpec {
        DOCUMENTS_SPECS[2].tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(DOCUMENTS_SPECS[2].member())
    }

    fn subjects(&self, input: &Value, cx: &ToolCtx) -> Subjects {
        let at = resolve_in(&*self.fs, cx, field(input, "path")).ok();
        Subjects::Listed(at.iter().map(Place::logical).collect())
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            let p = self.pair(input, cx).map_err(refused)?;
            let mut preview = vec![PreviewItem::new("From", &p.from.logical())];
            if let Ok(to) = self.target(&p).await {
                preview.push(PreviewItem::new("New file", &to.logical()));
            }
            let reversible = self.fs.reversible_at(&p.from);
            Ok(folder_access(&p.from, preview, reversible))
        }))
    }

    /// The conversion's time limit: at it the kit kills the work.
    fn timeout_ms(&self, _input: &Value, _cx: &ToolCtx) -> Option<u64> {
        Some(LIMIT_MS)
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let done = self.run(input, cx).await.unwrap_or_else(refused);
            ToolOutput::Done(done)
        })
    }
}
