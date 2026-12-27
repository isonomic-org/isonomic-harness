// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `read_file` on a document or a notebook: the text a reader gives (kept
//! for the next page) or the rendered cells, paged as a file would be.

use super::super::docs::{DocText, DOC_MAX};
use super::super::kinds::extension;
use super::super::lines::display_lines;
use super::super::notebook::render;
use super::super::text::{clip, strip_mark, thousands};
use super::super::{Entry, FsError, Place};
use super::page::{page, Ask};
use super::{FilesTool, Ran, READ_MAX, SHOWN_PATH};
use harness_core::kits::files_errors as code;
use harness_core::Value;

/// Page numbers a closing line names at most.
const BLANK_NAMED: usize = 20;

fn plural(n: u32, one: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    }
}

/// The header note of a document.
fn note(d: &DocText) -> String {
    let unit = match d.kind.as_str() {
        "PDF" => Some("page"),
        "sheet" => Some("sheet"),
        "slides" => Some("slide"),
        _ => None,
    };
    match unit {
        Some(u) if d.units > 0 => format!(" ({}, {}, as text)", d.kind, plural(d.units, u)),
        _ => format!(" ({}, as text)", d.kind),
    }
}

fn closing(d: &DocText) -> Vec<String> {
    let mut out = Vec::new();
    if !d.blank.is_empty() {
        let named: Vec<String> = d
            .blank
            .iter()
            .take(BLANK_NAMED)
            .map(u32::to_string)
            .collect();
        let more = match d.blank.len() > BLANK_NAMED {
            true => format!(" and {} more", d.blank.len() - BLANK_NAMED),
            false => String::new(),
        };
        out.push(format!("Pages with no text: {}{more}.\n", named.join(", ")));
    }
    if d.cut {
        out.push("The text was cut at 4 MiB.\n".into());
    }
    out
}

/// The page of a document's text that `read_file` shows.
pub(crate) fn document_page(logical: &str, d: &DocText, from: usize, cap: usize) -> String {
    let name = format!("{}{}", clip(logical, SHOWN_PATH), note(d));
    paged(&name, &d.text, Ask::From(from, None), cap, &closing(d)).0
}

/// Page `text` under `name`; the page and its first and last lines.
fn paged(
    name: &str,
    text: &str,
    ask: Ask,
    cap: usize,
    closing: &[String],
) -> (String, usize, usize, usize) {
    let lines = display_lines(text);
    let total = lines.len();
    if total == 0 {
        return (format!("{name} is empty.\n"), 0, 0, 0);
    }
    if let Ask::From(a, _) = ask {
        if a > total {
            return (
                format!("{name} has {total} lines; line {a} is past the end.\n"),
                0,
                0,
                total,
            );
        }
    }
    let p = page(name, &lines, 1, total, ask, cap, closing);
    (p.text, p.first, p.last, total)
}

fn meta(
    how: &str,
    version: &str,
    (first, last, total): (usize, usize, usize),
) -> Vec<(&'static str, Value)> {
    vec![
        ("version", Value::from(version)),
        ("first", Value::from(first as u64)),
        ("last", Value::from(last as u64)),
        ("total", Value::from(total as u64)),
        ("as", Value::from(how)),
    ]
}

impl FilesTool {
    pub(super) async fn read_document(
        &self,
        at: &Place,
        entry: &Entry,
        ask: Ask,
        cap: usize,
    ) -> Result<Ran, FsError> {
        let path = clip(&at.logical(), SHOWN_PATH);
        if entry.size > DOC_MAX {
            let m = format!(
                "{path} is {} bytes; the limit is {}.",
                thousands(entry.size),
                thousands(DOC_MAX)
            );
            return Err(FsError::new(code::TOO_LARGE, m));
        }
        let ext = extension(at.name()).unwrap_or_default();
        let reader = self
            .kit
            .reader
            .as_ref()
            .filter(|r| r.kinds().contains(&ext));
        let Some(reader) = reader else {
            return Err(FsError::new(
                code::NO_READER,
                format!("No reader for .{ext} on this device."),
            ));
        };
        let version = self
            .fs()
            .version(at)
            .await?
            .unwrap_or_else(|| super::super::Version(String::new()));
        let cached = self.kit.docs().get(at, &version);
        let doc = match cached {
            Some(d) => d,
            None => {
                let d = reader.extract(at, &version).await?;
                self.kit.docs().put(at, &version, d.clone());
                d
            }
        };
        let name = format!("{path}{}", note(&doc));
        let (text, first, last, total) = paged(&name, &doc.text, ask, cap, &closing(&doc));
        Ok(Ran {
            text,
            meta: meta("document", version.as_str(), (first, last, total)),
        })
    }

    pub(super) async fn read_notebook(
        &self,
        at: &Place,
        ask: Ask,
        cap: usize,
    ) -> Result<Ran, FsError> {
        let path = clip(&at.logical(), SHOWN_PATH);
        let opened = self.fs().open(at, READ_MAX).await?;
        let bad = || FsError::new(code::NOT_TEXT, format!("{path} is not a valid notebook."));
        let (text, cells) = render(strip_mark(&opened.text)).map_err(|_| bad())?;
        let name = format!(
            "{path} (notebook, {cells} {}, as text)",
            if cells == 1 { "cell" } else { "cells" }
        );
        let (text, first, last, total) = paged(&name, &text, ask, cap, &[]);
        Ok(Ran {
            text,
            meta: meta("notebook", opened.version.as_str(), (first, last, total)),
        })
    }
}
