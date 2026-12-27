// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `list_dir` and `read_file` once their places are resolved, and the
//! close names a miss gives. Every result is built to fit `cap`.

use super::super::kinds::{kind_of, Kind};
use super::super::lines::display_lines;
use super::super::near::close_names;
use super::super::text::{clip, date, strip_mark, thousands, Out};
use super::super::{Entry, FsError, Place};
use super::input::{text, token, whole};
use super::page::{page, Ask};
use super::{FilesTool, Ran, NESTED_MAX, READ_MAX, SHOWN_PATH, WINDOW_MAX};
use harness_core::kits::files_errors as code;
use harness_core::Value;
use harness_tools::ToolCtx;

/// Stats a close-names walk makes at most.
const STATS_MAX: usize = 8;

/// One row of a listing: its path inside the listed folder, its level
/// (0 first) and its text.
struct Row {
    path: String,
    text: String,
}

fn input_error(m: &str) -> FsError {
    FsError::new("tool.input", m)
}

fn row(e: &Entry, level: usize) -> String {
    let pad = "  ".repeat(level);
    let name = clip(&e.name, SHOWN_PATH);
    match e.dir {
        true => format!("{pad}{name}/\n"),
        false => format!("{pad}{name}  {} bytes  {}\n", e.size, date(e.modified)),
    }
}

impl FilesTool {
    /// `files.not_found` for `at`, with the names close to the missing
    /// segment (rule 7 of the files doc). Other errors pass.
    pub(super) async fn with_close_names(&self, at: &Place, e: FsError) -> FsError {
        if e.code != code::NOT_FOUND || at.path.is_empty() {
            return e;
        }
        let segments: Vec<&str> = at.path.split('/').collect();
        let mut deep = 0;
        for (i, _) in segments.iter().enumerate().take(STATS_MAX) {
            let step = Place {
                path: segments[..=i].join("/"),
                ..at.clone()
            };
            match self.fs().stat(&step).await {
                Ok(Some(entry)) if entry.dir => deep = i + 1,
                _ => break,
            }
        }
        if deep >= segments.len() {
            return e;
        }
        let folder = Place {
            path: segments[..deep].join("/"),
            ..at.clone()
        };
        let Ok(entries) = self.fs().list(&folder).await else {
            return e;
        };
        let shown: Vec<(String, &Entry)> = entries
            .iter()
            .map(|en| {
                let p = Place {
                    path: [folder.path.as_str(), &en.name]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .copied()
                        .collect::<Vec<_>>()
                        .join("/"),
                    ..at.clone()
                };
                (p.logical(), en)
            })
            .filter(|(_, en)| {
                !Place {
                    path: en.name.clone(),
                    ..at.clone()
                }
                .in_vcs()
            })
            .collect();
        let names: Vec<&str> = shown.iter().map(|(_, en)| en.name.as_str()).collect();
        let close = close_names(segments[deep], &names, 3);
        if close.is_empty() {
            return e;
        }
        let list: Vec<String> = close
            .iter()
            .filter_map(|n| shown.iter().find(|(_, en)| en.name == *n))
            .map(|(p, en)| clip(&format!("{p}{}", if en.dir { "/" } else { "" }), SHOWN_PATH))
            .collect();
        let missing = Place {
            path: segments[..=deep].join("/"),
            ..at.clone()
        };
        let lead = match deep + 1 == segments.len() {
            true => format!("Nothing is at {}.", clip(&at.logical(), SHOWN_PATH)),
            false => format!("{} is not there.", clip(&missing.logical(), SHOWN_PATH)),
        };
        FsError::new(
            code::NOT_FOUND,
            format!("{lead} Close names: {}.", list.join(", ")),
        )
    }

    /// The rows of a listing to `depth` levels, in output order.
    async fn rows(&self, at: &Place, depth: usize) -> Result<Vec<Row>, FsError> {
        let top = self.fs().list(at).await?;
        let mut out = Vec::new();
        // A stack of (entries, next index, level, folder path inside `at`).
        let mut stack: Vec<(Vec<Entry>, usize, usize, String)> = vec![(top, 0, 0, String::new())];
        while let Some((entries, i, level, base)) = stack.last_mut() {
            let (level, base) = (*level, base.clone());
            if *i >= entries.len() || (level > 0 && *i >= NESTED_MAX) {
                let left = entries.len().saturating_sub(*i);
                if level > 0 && left > 0 {
                    let pad = "  ".repeat(level);
                    out.push(Row {
                        path: String::new(),
                        text: format!("{pad}({left} more)\n"),
                    });
                }
                stack.pop();
                continue;
            }
            let e = entries[*i].clone();
            *i += 1;
            let path = if base.is_empty() {
                e.name.clone()
            } else {
                format!("{base}/{}", e.name)
            };
            out.push(Row {
                path: path.clone(),
                text: row(&e, level),
            });
            let inside = Place {
                path: if at.path.is_empty() {
                    path.clone()
                } else {
                    format!("{}/{path}", at.path)
                },
                ..at.clone()
            };
            if e.dir && level + 1 < depth && !inside.in_vcs() {
                let children = self.fs().list(&inside).await?;
                stack.push((children, 0, level + 1, path));
            }
        }
        Ok(out)
    }

    pub(super) async fn list(
        &self,
        input: &Value,
        cx: &ToolCtx,
        at: &Place,
        cap: usize,
    ) -> Result<Ran, FsError> {
        let depth = whole(input, "depth")?.unwrap_or(1);
        if !(1..=3).contains(&depth) {
            return Err(input_error("depth is 1, 2 or 3."));
        }
        let after = token(input, "after");
        let root = text(input, "path").trim().is_empty();
        let rows: Vec<Row> = if root {
            // By label, so that `after` continues a long listing.
            let mut linked = self.fs().linked(&cx.app);
            if self.kit.has_attached(&cx.session) {
                linked.push(super::attach::linked(&cx.session));
            }
            linked.sort_by(|a, b| a.label.cmp(&b.label));
            linked
                .into_iter()
                .map(|l| {
                    let ro = if l.read_only { " (read only)" } else { "" };
                    Row {
                        text: format!("{}/{ro}\n", clip(&l.label, SHOWN_PATH)),
                        path: l.label,
                    }
                })
                .collect()
        } else {
            match self.rows(at, depth as usize).await {
                Ok(rows) => rows,
                Err(e) => return Err(self.with_close_names(at, e).await),
            }
        };
        let title = match root {
            true => "Linked folders:\n".to_owned(),
            false => format!("{}:\n", clip(&at.logical(), SHOWN_PATH)),
        };
        let start = match after.as_str() {
            "" => 0,
            // At depth 1 any name continues the sorted listing.
            x if depth == 1 => rows
                .iter()
                .position(|r| r.path.as_str() > x)
                .unwrap_or(rows.len()),
            x => match rows.iter().position(|r| r.path == x) {
                Some(i) => i + 1,
                None => return Err(input_error("after is the value the last result gave.")),
            },
        };
        let rest = &rows[start..];
        let more = |left: usize, last: &str| {
            format!("{left} more. Call again with after = {last} to go on.\n")
        };
        // Each row leaves room for the closing line that would name it in
        // full: `after` continues from exactly the last entry shown.
        let mut out = Out::new(cap);
        out.add(&title, 0);
        let counted = |from: usize| rest[from..].iter().filter(|r| !r.path.is_empty()).count();
        let mut last_path = "";
        for (shown, r) in rest.iter().enumerate() {
            let last = shown + 1 == rest.len();
            let name = if r.path.is_empty() {
                last_path
            } else {
                r.path.as_str()
            };
            let room = if last {
                0
            } else {
                more(counted(shown), name).len()
            };
            if !out.add(&r.text, room) {
                if shown == 0 {
                    let m = format!(
                        "A name in this folder is too long to list: {}",
                        clip(&r.path, SHOWN_PATH)
                    );
                    return Err(FsError::new(code::TOO_LARGE, m));
                }
                out.add(&more(counted(shown), last_path), 0);
                return Ok(out.buf.into());
            }
            last_path = name;
        }
        if rest.is_empty() {
            out.add("(empty)\n", 0);
        }
        Ok(out.buf.into())
    }

    pub(super) async fn read(
        &self,
        input: &Value,
        cx: &ToolCtx,
        at: &Place,
        cap: usize,
    ) -> Result<Ran, FsError> {
        let ask = match (whole(input, "from_line")?, whole(input, "lines")?) {
            (Some(0), _) => {
                return Err(input_error(
                    "from_line is 1 or more, or -N for the last N lines.",
                ))
            }
            (_, Some(n)) if n < 1 => return Err(input_error("lines is 1 or more.")),
            (Some(k), most) if k < 0 => {
                Ask::Tail((k.unsigned_abs() as usize).min(most.map_or(usize::MAX, |m| m as usize)))
            }
            (from, most) => Ask::From(from.unwrap_or(1) as usize, most.map(|m| m as usize)),
        };
        let path = clip(&at.logical(), SHOWN_PATH);
        let entry = match self.fs().stat(at).await {
            Ok(Some(e)) => e,
            Ok(None) => {
                let e = FsError::new(code::NOT_FOUND, format!("Nothing is at {path}."));
                return Err(self.with_close_names(at, e).await);
            }
            Err(e) => return Err(self.with_close_names(at, e).await),
        };
        if entry.dir {
            return Err(FsError::new(
                code::IS_FOLDER,
                format!("{path} is a folder. Use list_dir."),
            ));
        }
        match kind_of(at.name()) {
            Kind::Image(w) | Kind::Binary(w) => {
                let m = format!(
                    "{path} is {w} ({} bytes); these tools read text.",
                    thousands(entry.size)
                );
                return Err(FsError::new(code::NOT_TEXT, m));
            }
            Kind::Document(_) => return self.read_document(at, &entry, ask, cap).await,
            Kind::Notebook => return self.read_notebook(at, ask, cap).await,
            Kind::Text | Kind::Json => {}
        }
        if entry.size > WINDOW_MAX {
            let m = format!(
                "{path} is {} bytes; the limit is {}. Use search_files to find lines in it.",
                thousands(entry.size),
                thousands(WINDOW_MAX)
            );
            return Err(FsError::new(code::TOO_LARGE, m));
        }
        let (body, from, total, version, utf16) = if entry.size as usize <= READ_MAX {
            let opened = self.fs().open(at, READ_MAX).await?;
            let shown = strip_mark(&opened.text).to_owned();
            (shown, 1, 0, opened.version, opened.utf16)
        } else {
            let (first, most) = match ask {
                Ask::From(a, m) => (a, m.unwrap_or(usize::MAX)),
                Ask::Tail(k) => (0, k),
            };
            let w = self.fs().read_window(at, first, most, cap).await?;
            let shown = if w.first == 1 {
                strip_mark(&w.text).to_owned()
            } else {
                w.text
            };
            (shown, w.first.max(1), w.total, w.version, w.utf16)
        };
        let lines = display_lines(&body);
        let total = if from == 1 && total == 0 {
            lines.len()
        } else {
            total.max(lines.len())
        };
        let note = if utf16 { " (UTF-16)" } else { "" };
        let name = format!("{path}{note}");
        let meta = |first: usize, last: usize| {
            vec![
                ("version", Value::from(version.as_str())),
                ("first", Value::from(first as u64)),
                ("last", Value::from(last as u64)),
                ("total", Value::from(total as u64)),
            ]
        };
        if total == 0 {
            self.kit.seen(&cx.session, |s| {
                s.read(&at.folder, &at.path, &version, 1, 0, 0)
            });
            return Ok(Ran {
                text: format!("{name} is empty.\n"),
                meta: meta(0, 0),
            });
        }
        if let Ask::From(a, _) = ask {
            if a > total {
                return Ok(format!("{name} has {total} lines; line {a} is past the end.\n").into());
            }
        }
        let p = page(&name, &lines, from, total, ask, cap, &[]);
        self.kit.seen(&cx.session, |s| {
            s.read(&at.folder, &at.path, &version, p.first, p.last, total)
        });
        Ok(Ran {
            text: p.text,
            meta: meta(p.first, p.last),
        })
    }
}
