// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `write_file` and `edit_file`: the checks made before anyone is asked,
//! the version guard, line endings and the mark, the ladder, and what the
//! result and its meta say about the change.

use super::super::diff::delta;
use super::super::hint::miss_hint;
use super::super::json_check::json_error;
use super::super::kinds::{kind_of, Kind};
use super::super::ladder::{replace_one, Found, Step};
use super::super::lines::{display_lines, display_starts, Source};
use super::super::placeholder::placeholder_line;
use super::super::text::{clip, crlf_style, strip_mark, thousands, to_crlf, Out, MARK};
use super::super::{ChangeId, FsError, Opened, Place, Version, WriteOpts};
use super::input::{flag, text};
use super::{FilesTool, Ran, READ_MAX, SHOWN_PATH};
use harness_core::kits::files_errors as code;
use harness_core::{Number, Value};
use harness_tools::ToolCtx;

fn shown(at: &Place) -> String {
    clip(&at.logical(), SHOWN_PATH)
}

fn input_error(m: &str) -> FsError {
    FsError::new("tool.input", m)
}

fn stale(at: &Place, how: &str) -> FsError {
    FsError::new(code::STALE, format!("{} {how}", shown(at)))
}

fn n(v: usize) -> Value {
    Value::Number(Number::Unsigned(v as u64))
}

/// The meta facts of a change from `old` to `new`.
fn change_meta(version: &Version, old: &str, new: &str) -> Vec<(&'static str, Value)> {
    let d = delta(strip_mark(old), strip_mark(new));
    let mut facts = vec![
        ("version", Value::from(version.as_str())),
        ("added", n(d.added)),
        ("removed", n(d.removed)),
    ];
    if let Some(hunks) = d.hunks {
        let rows = hunks.into_iter().map(|h| {
            Value::object([
                ("old_start", n(h.old_start)),
                ("old_lines", n(h.old_lines)),
                ("new_start", n(h.new_start)),
                ("new_lines", n(h.new_lines)),
                ("text", Value::from(h.text)),
            ])
        });
        facts.push(("diff", Value::Array(rows.collect())));
    }
    facts
}

/// The JSON warning line, when the change broke a file that parsed.
fn json_warning(at: &Place, old: Option<&str>, new: &str) -> Option<String> {
    if kind_of(at.name()) != Kind::Json {
        return None;
    }
    let (l, c) = json_error(strip_mark(new))?;
    if old.is_some_and(|o| json_error(strip_mark(o)).is_none()) || old.is_none() {
        return Some(format!(
            "\nWarning: {} is not valid JSON at line {l}, column {c}.",
            shown(at)
        ));
    }
    None
}

impl FilesTool {
    fn utf16(at: &Place) -> FsError {
        FsError::new(
            code::NOT_TEXT,
            format!("{} is UTF-16. Only UTF-8 files are changed.", shown(at)),
        )
    }

    /// The file as it is, for a change: `None` when nothing is there.
    async fn current(&self, at: &Place) -> Result<Option<Opened>, FsError> {
        match self.fs().stat(at).await? {
            None => Ok(None),
            Some(e) if e.dir => Err(FsError::new(
                code::IS_FOLDER,
                format!("{} is a folder.", shown(at)),
            )),
            Some(e) if e.size as usize > READ_MAX => Err(FsError::new(
                code::TOO_LARGE,
                format!(
                    "{} is {} bytes; the limit is {}.",
                    shown(at),
                    thousands(e.size),
                    thousands(READ_MAX as u64)
                ),
            )),
            Some(_) => {
                let opened = self.fs().open(at, READ_MAX).await?;
                match opened.utf16 {
                    true => Err(Self::utf16(at)),
                    false => Ok(Some(opened)),
                }
            }
        }
    }

    /// Whether this session saw all of the file at `version`.
    fn guard(&self, cx: &ToolCtx, at: &Place, version: &Version) -> Result<(), FsError> {
        let seen = self
            .kit
            .seen(&cx.session, |s| s.get(&at.folder, &at.path).cloned());
        match seen {
            Some(s) if !s.full() => Err(not_read(at)),
            None => Err(not_read(at)),
            Some(s) if s.version != *version => {
                Err(stale(at, "changed since it was read. Read it again."))
            }
            Some(_) => Ok(()),
        }
    }

    /// What `write_file` refuses before anyone is asked.
    pub(super) async fn write_check(
        &self,
        input: &Value,
        cx: &ToolCtx,
        at: &Place,
    ) -> Result<(), FsError> {
        let body = text(input, "text");
        if body.contains('\0') {
            return Err(FsError::new(code::NOT_TEXT, "text holds a NUL byte."));
        }
        let append = flag(input, "append");
        let now = match append {
            true => None,
            false => self.current(at).await?,
        };
        if let Some(line) = placeholder_line(body, now.as_ref().map_or("", |o| o.text.as_str())) {
            let m = format!("Line {line} of text stands for omitted content. Give the full text, or use edit_file for a small change.");
            return Err(FsError::new(code::PLACEHOLDER, m));
        }
        if let Some(old) = &now {
            self.guard(cx, at, &old.version)?;
        }
        let size = body.len()
            + if append {
                self.fs().stat(at).await?.map_or(0, |e| e.size as usize)
            } else {
                0
            };
        if size > READ_MAX {
            let m = format!(
                "{} would be {} bytes; the limit is {}.",
                shown(at),
                thousands(size as u64),
                thousands(READ_MAX as u64)
            );
            return Err(FsError::new(code::TOO_LARGE, m));
        }
        Ok(())
    }

    pub(super) async fn write(
        &self,
        input: &Value,
        cx: &ToolCtx,
        at: &Place,
        by: &ChangeId,
        keep: bool,
    ) -> Result<Ran, FsError> {
        let body = text(input, "text");
        let path = shown(at);
        if flag(input, "append") {
            let before = self.fs().stat(at).await?;
            let mut add = body.to_owned();
            if before.as_ref().is_some_and(|e| !e.dir) {
                let head = self
                    .fs()
                    .read_window(at, 1, 64, 4096)
                    .await
                    .map(|w| w.text)
                    .unwrap_or_default();
                if crlf_style(&head) {
                    add = to_crlf(&add);
                }
            }
            let opts = WriteOpts {
                append: true,
                keep,
                ..WriteOpts::default()
            };
            let version = self.fs().write_if(at, &add, &opts, by).await?;
            self.kit
                .seen(&cx.session, |s| s.wrote(&at.folder, &at.path, &version));
            let len = add.len() as u64;
            let mut meta = vec![
                ("version", Value::from(version.as_str())),
                ("added", n(add.lines().count())),
                ("removed", n(0)),
            ];
            let text = match before {
                None => {
                    meta.push(("created", Value::Bool(true)));
                    format!("Created {path} ({len} bytes).")
                }
                Some(e) => format!(
                    "Appended {len} bytes to {path} (now {} bytes).",
                    e.size + len
                ),
            };
            return Ok(Ran { text, meta });
        }
        let old = self.current(at).await?;
        let mut new = body.to_owned();
        let opts = match &old {
            None => WriteOpts {
                create: true,
                keep,
                ..WriteOpts::default()
            },
            Some(o) => {
                self.guard(cx, at, &o.version)?;
                if crlf_style(&o.text) {
                    new = to_crlf(&new);
                }
                if o.text.starts_with(MARK) && !new.starts_with(MARK) {
                    new.insert(0, MARK);
                }
                WriteOpts {
                    keep,
                    expected: Some(o.version.clone()),
                    ..WriteOpts::default()
                }
            }
        };
        let version = match self.fs().write_if(at, &new, &opts, by).await {
            Err(e) if e.code == code::STALE && old.is_some() => {
                return Err(stale(at, "changed since it was read. Read it again."))
            }
            other => other?,
        };
        self.kit
            .seen(&cx.session, |s| s.wrote(&at.folder, &at.path, &version));
        let len = new.len();
        let was = old.as_ref().map(|o| o.text.as_str());
        let mut meta = change_meta(&version, was.unwrap_or(""), &new);
        let mut text = match &old {
            None => {
                meta.push(("created", Value::Bool(true)));
                format!("Created {path} ({len} bytes).")
            }
            Some(o) => format!("Replaced {path} ({len} bytes, was {}).", o.text.len()),
        };
        if let Some(w) = json_warning(at, was, &new) {
            text.push_str(&w);
            meta.push(("warning", Value::from("json")));
        }
        Ok(Ran { text, meta })
    }

    /// What `edit_file` refuses before anyone is asked.
    pub(super) fn edit_check(&self, input: &Value) -> Result<(), FsError> {
        let (find, replace) = (text(input, "find"), text(input, "replace"));
        if find.is_empty() {
            return Err(input_error(
                "find is empty; give the text to replace, or use write_file.",
            ));
        }
        if let Some(line) = placeholder_line(replace, find) {
            let m =
                format!("Line {line} of replace stands for omitted content. Give the full text.");
            return Err(FsError::new(code::PLACEHOLDER, m));
        }
        Ok(())
    }

    pub(super) async fn edit(
        &self,
        input: &Value,
        cx: &ToolCtx,
        at: &Place,
        by: &ChangeId,
        cap: usize,
        keep: bool,
    ) -> Result<Ran, FsError> {
        let (find, replace) = (text(input, "find"), text(input, "replace"));
        if find == replace {
            return Ok("No change: find and replace are the same."
                .to_owned()
                .into());
        }
        for round in 0..2 {
            let old = match self.current(at).await {
                Ok(Some(o)) => o,
                Ok(None) => {
                    let e = FsError::new(code::NOT_FOUND, format!("Nothing is at {}.", shown(at)));
                    return Err(self.with_close_names(at, e).await);
                }
                Err(e) => return Err(self.with_close_names(at, e).await),
            };
            let (new, made) = edited(at, &old.text, find, replace, flag(input, "all"), cap)?;
            let opts = WriteOpts {
                keep,
                expected: Some(old.version.clone()),
                expect: Some(old.text.clone()),
                ..WriteOpts::default()
            };
            let version = match self.fs().write_if(at, &new, &opts, by).await {
                Err(e) if e.code == code::STALE && round == 0 => continue,
                Err(e) if e.code == code::STALE => {
                    return Err(stale(at, "changed while it was being edited. Try again."))
                }
                other => other?,
            };
            self.kit
                .seen(&cx.session, |s| s.wrote(&at.folder, &at.path, &version));
            let mut meta = change_meta(&version, &old.text, &new);
            meta.push(("step", Value::from(made.step)));
            meta.push(("places", n(made.places)));
            let mut text = made.text;
            if let Some(w) = json_warning(at, Some(&old.text), &new) {
                text.push_str(&w);
                meta.push(("warning", Value::from("json")));
            }
            return Ok(Ran { text, meta });
        }
        Err(stale(at, "changed while it was being edited. Try again."))
    }
}

fn not_read(at: &Place) -> FsError {
    FsError::new(
        code::NOT_READ,
        format!(
            "{} exists and this session has not read all of it. Read it, or use edit_file.",
            shown(at)
        ),
    )
}

/// What an edit made, for its result.
struct Made {
    text: String,
    step: &'static str,
    places: usize,
}

/// The file after the edit, and what the result says.
fn edited(
    at: &Place,
    content: &str,
    find: &str,
    replace: &str,
    all: bool,
    cap: usize,
) -> Result<(String, Made), FsError> {
    let path = shown(at);
    let missed = |extra: &str| {
        let head = format!("find matched nowhere in {path}.{extra}");
        let room = cap.saturating_sub(head.len());
        FsError::new(
            code::NO_MATCH,
            format!("{head}{}", miss_hint(content, find, replace, room)),
        )
    };
    if all {
        let count = content.matches(find).count();
        if count == 0 {
            return Err(missed(" all needs the exact text."));
        }
        let first = content.find(find).unwrap_or(0);
        let new = content.replace(find, replace);
        let line = line_at(&new, first);
        let word = if count == 1 { "place" } else { "places" };
        let text = format!("Edited {path}: {count} {word} replaced, the first on line {line}.");
        return Ok((
            new,
            Made {
                text,
                step: "exact",
                places: count,
            },
        ));
    }
    match replace_one(content, find, replace) {
        Found::One {
            text,
            step,
            line,
            indent,
        } => {
            let shown = shown_lines(&path, &text, step, line, replace, indent, cap);
            let step = match step {
                Step::Exact => "exact",
                Step::TrimEnd => "trim_end",
                Step::Trim => "trim",
                Step::Normalised => "normalised",
            };
            Ok((
                text,
                Made {
                    text: shown,
                    step,
                    places: 1,
                },
            ))
        }
        Found::None => Err(missed("")),
        Found::Many(lines) => {
            let starts = display_starts(content);
            let mut on: Vec<usize> = lines
                .iter()
                .map(|l| starts.get(l - 1).copied().unwrap_or(*l))
                .collect();
            on.dedup();
            let list: Vec<String> = on.iter().take(20).map(usize::to_string).collect();
            Err(FsError::new(
                code::MANY_MATCHES,
                format!(
                    "find matched {} places, on lines {}. Give more lines so it matches one.",
                    lines.len(),
                    list.join(", ")
                ),
            ))
        }
    }
}

/// The display line that byte offset `at` of `text` falls on.
fn line_at(text: &str, at: usize) -> usize {
    let lines = display_lines(text);
    let mut end = 0;
    for (i, l) in lines.iter().enumerate() {
        end += l.len();
        if end > at {
            return i + 1;
        }
    }
    lines.len().max(1)
}

/// `Edited P, matched by ... Lines A to B now read:` and those lines.
fn shown_lines(
    path: &str,
    text: &str,
    step: Step,
    line: usize,
    replace: &str,
    indent: bool,
    cap: usize,
) -> String {
    let how = match step {
        Step::Exact => "the exact text",
        Step::TrimEnd => "whole lines, ignoring trailing spaces",
        Step::Trim => "whole lines, ignoring spaces at line ends",
        Step::Normalised => "whole lines, ignoring spaces and typographic punctuation",
    };
    let adjusted = if indent {
        " Indentation was adjusted to the file."
    } else {
        ""
    };
    let starts = display_starts(text);
    let Some(first) = starts.get(line - 1).copied() else {
        return format!("Edited {path}, matched by {how}. The matched lines were removed from the end.{adjusted}");
    };
    let new_lines = display_lines(text);
    let count = Source::parse(replace).lines.len().max(1);
    let end = starts
        .get(line - 1 + count)
        .map_or(new_lines.len(), |s| s - 1)
        .max(first);
    let head =
        format!("Edited {path}, matched by {how}. Lines {first} to {end} now read:{adjusted}\n");
    let mut out = Out::new(cap);
    out.add(&head, 0);
    let rows = &new_lines[first - 1..end];
    for (i, l) in rows.iter().enumerate() {
        let more = format!("({} more lines changed.)\n", rows.len() - i);
        if !out.add(l, more.len()) {
            out.add(&more, 0);
            break;
        }
    }
    out.buf
}
