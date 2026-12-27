// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `search_files`: names by a forgiving match or a wildcard, lines by
//! text or a pattern; pages that go on by count or after a hit; context
//! around a few hits; the stop and skip lines.

use super::super::glob::Glob;
use super::super::lines::{context_text, display_lines};
use super::super::secret::sensitive;
use super::super::text::{clip, thousands, Out};
use super::super::{After, Findings, FsError, Hit, Mode, Place, Query, Stop};
use super::input::{text, token};
use super::{FilesTool, Ran, HITS_LIMIT, NAMES_LIMIT, SHOWN_PATH};
use harness_core::kits::files_errors as code;
use harness_core::Value;

/// Room kept for the longest closing line of a content search.
const CLOSING_ROOM: usize = 240;
/// Room kept for the skip line.
const SKIP_ROOM: usize = 60;
/// The most hits that get context lines.
const CONTEXT_HITS: usize = 3;

fn input_error(m: &str) -> FsError {
    FsError::new("tool.input", m)
}

fn bad_after() -> FsError {
    input_error("after is the value the last result gave.")
}

fn stop_line(f: &Findings) -> Option<String> {
    match f.stopped? {
        Stop::Time => Some(format!(
            "Stopped after {} s ({} entries); results are partial. Narrow the folder.\n",
            f.seconds,
            thousands(f.entries)
        )),
        Stop::Entries => Some(format!(
            "Stopped after {} entries; results are partial. Narrow the folder.\n",
            thousands(f.entries)
        )),
    }
}

fn skip_line(f: &Findings) -> Option<String> {
    let s = f.skipped;
    let parts: Vec<String> = [
        (s.not_text, "not text"),
        (s.too_large, "too large"),
        (s.secret, "secret-like"),
    ]
    .iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, w)| format!("{n} {w}"))
    .collect();
    (!parts.is_empty()).then(|| format!("Skipped: {}.\n", parts.join(", ")))
}

impl FilesTool {
    pub(super) async fn search(
        &self,
        input: &Value,
        at: &Place,
        cap: usize,
    ) -> Result<Ran, FsError> {
        let query = text(input, "query");
        if query.trim().is_empty() {
            return Err(input_error("query is empty."));
        }
        let mode = match text(input, "in") {
            "" | "names" if Glob::is_wild(query) => Mode::Wildcard,
            "" | "names" => Mode::Names,
            "text" => Mode::Text,
            "regex" => Mode::Regex,
            _ => return Err(input_error("in is names, text or regex.")),
        };
        // A last segment with a wildcard names the files to look into.
        let (folder, only) = match Glob::is_wild(at.name()) && !at.path.is_empty() {
            true => {
                let (up, last) = at.path.rsplit_once('/').unwrap_or(("", &at.path));
                let up = Place {
                    path: up.to_owned(),
                    ..at.clone()
                };
                (up, Some(last.to_owned()))
            }
            false => (at.clone(), None),
        };
        match self.fs().stat(&folder).await {
            Ok(Some(e)) if !e.dir && mode.content() && sensitive(&folder.path) => {
                let m = format!(
                    "Read {} with read_file.",
                    clip(&folder.logical(), SHOWN_PATH)
                );
                return Err(input_error(&m));
            }
            Ok(Some(_)) => {}
            Ok(None) => {
                let e = FsError::new(
                    code::NOT_FOUND,
                    format!("Nothing is at {}.", clip(&folder.logical(), SHOWN_PATH)),
                );
                return Err(self.with_close_names(&folder, e).await);
            }
            Err(e) => return Err(self.with_close_names(&folder, e).await),
        }
        let after = token(input, "after");
        let (after, from) = match (mode.content(), after.as_str()) {
            (_, "") => (None, 0),
            (false, n) => {
                let k: usize = n.parse().map_err(|_| bad_after())?;
                (Some(After::Count(k)), k)
            }
            (true, t) => (Some(self.after_hit(&folder, t)?), 0),
        };
        let q = Query {
            mode,
            query,
            only: only.as_deref(),
            after: after.clone(),
            limit: if mode.content() {
                HITS_LIMIT
            } else {
                NAMES_LIMIT
            },
        };
        let found = self
            .fs()
            .find(&folder, &q)
            .await
            .map_err(|e| match e.code {
                code::NOT_FOUND => e,
                _ => e,
            })?;
        let text = match mode.content() {
            true => {
                self.content_rows(&folder, &found, after.is_none(), cap)
                    .await
            }
            false => names_rows(&folder, &found, from, cap),
        };
        Ok(text.into())
    }

    /// `PATH:LINE` inside the searched folder (or the searched file).
    fn after_hit(&self, at: &Place, token: &str) -> Result<After, FsError> {
        let (path, line) = token.rsplit_once(':').ok_or_else(bad_after)?;
        let line: usize = line.trim().parse().map_err(|_| bad_after())?;
        let linked = self.fs().linked(&at.app);
        let place = super::super::resolve(&at.app, &linked, path).map_err(|_| bad_after())?;
        let inside = place.folder == at.folder
            && (at.path.is_empty()
                || place.path == at.path
                || place.path.starts_with(&format!("{}/", at.path)));
        if line == 0 || !inside {
            return Err(bad_after());
        }
        Ok(After::Hit {
            path: place.path,
            line,
        })
    }

    async fn content_rows(&self, at: &Place, f: &Findings, fresh: bool, cap: usize) -> String {
        let logical = |h: &Hit| clip(&format!("{}/{}", at.label, h.path), SHOWN_PATH);
        let hit_row = |h: &Hit| {
            let (line, body) = h.line.clone().unwrap_or((0, String::new()));
            format!("{}:{line}: {body}\n", logical(h))
        };
        let stop = stop_line(f);
        let skip = skip_line(f);
        if f.hits.is_empty() && stop.is_none() {
            let mut out = format!(
                "Nothing under {} matches.\n",
                clip(&at.logical(), SHOWN_PATH)
            );
            if let Some(s) = skip.filter(|s| out.len() + s.len() <= cap) {
                out.push_str(&s);
            }
            return out;
        }
        if fresh && stop.is_none() && !f.more && (1..=CONTEXT_HITS).contains(&f.hits.len()) {
            if let Some(rows) = self.with_context(at, &f.hits, &logical, &hit_row).await {
                let all = format!("{rows}{}", skip.clone().unwrap_or_default());
                if all.len() <= cap {
                    return all;
                }
            }
        }
        let mut out = Out::new(cap);
        if let Some(s) = &stop {
            out.add(s, 0);
        }
        let mut shown = 0;
        for h in &f.hits {
            if !out.add(&hit_row(h), CLOSING_ROOM + SKIP_ROOM) {
                break;
            }
            shown += 1;
        }
        let token = |h: &Hit| format!("{}:{}", logical(h), h.line.as_ref().map_or(0, |l| l.0));
        let left = f.hits.len() - shown;
        if shown > 0 && left > 0 {
            out.add(
                &format!(
                    "{left} more. Call again with after = {} to go on.\n",
                    token(&f.hits[shown - 1])
                ),
                0,
            );
        } else if shown > 0 && f.more {
            let line = format!(
                "More than {HITS_LIMIT} matches. Call again with after = {} to go on, or narrow the query.\n",
                token(&f.hits[shown - 1])
            );
            out.add(&line, 0);
        }
        if let Some(s) = skip {
            out.add(&s, 0);
        }
        out.buf
    }

    /// The hit rows with two lines of context each side, merged per file;
    /// `None` when a window read fails.
    async fn with_context(
        &self,
        at: &Place,
        hits: &[Hit],
        logical: &(dyn Fn(&Hit) -> String + Sync),
        hit_row: &(dyn Fn(&Hit) -> String + Sync),
    ) -> Option<String> {
        // (hit, first, last, lines first..=last)
        let mut spans: Vec<(&Hit, usize, usize, Vec<String>)> = Vec::new();
        for h in hits {
            let line = h.line.as_ref()?.0;
            let file = Place {
                path: h.path.clone(),
                ..at.clone()
            };
            let first = line.saturating_sub(2).max(1);
            let w = self.fs().read_window(&file, first, 5, 4096).await.ok()?;
            let rows: Vec<String> = display_lines(&w.text)
                .into_iter()
                .map(str::to_owned)
                .collect();
            let last = (line + 2).min(w.total).max(line);
            spans.push((h, w.first.max(1), last, rows));
        }
        let mut out = String::new();
        let mut shown: Option<(&str, usize)> = None;
        for (k, (h, first, last, rows)) in spans.iter().enumerate() {
            let mut from = *first;
            match shown {
                Some((p, end)) if p == h.path && end + 1 >= *first => from = end + 1,
                Some(_) => out.push_str("--\n"),
                None => {}
            }
            // A later hit of the same file inside this span shows as a hit.
            let hit_lines: Vec<usize> = spans[k..]
                .iter()
                .filter(|s| s.0.path == h.path)
                .filter_map(|s| s.0.line.as_ref().map(|l| l.0))
                .collect();
            for n in from..=*last {
                let Some(body) = rows.get(n - first) else {
                    break;
                };
                match spans[k..]
                    .iter()
                    .find(|s| s.0.path == h.path && s.0.line.as_ref().map(|l| l.0) == Some(n))
                {
                    Some(s) => out.push_str(&hit_row(s.0)),
                    None if hit_lines.contains(&n) => {}
                    None => out.push_str(&format!("{}-{n}- {}\n", logical(h), context_text(body))),
                }
            }
            shown = Some((
                h.path.as_str(),
                (*last).max(shown.filter(|s| s.0 == h.path).map_or(0, |s| s.1)),
            ));
        }
        Some(out)
    }
}

fn names_rows(at: &Place, f: &Findings, from: usize, cap: usize) -> String {
    let stop = stop_line(f);
    if f.hits.is_empty() && stop.is_none() {
        return format!(
            "Nothing under {} matches.\n",
            clip(&at.logical(), SHOWN_PATH)
        );
    }
    let worst = format!(
        "More than {} names. Call again with after = {} to go on, or narrow the query.\n",
        thousands(NAMES_LIMIT as u64),
        usize::MAX
    );
    let mut out = Out::new(cap);
    if let Some(s) = &stop {
        out.add(s, 0);
    }
    let mut shown = 0;
    for (n, h) in f.hits.iter().enumerate() {
        let path = clip(&format!("{}/{}", at.label, h.path), SHOWN_PATH);
        let row = if h.dir {
            format!("{path}/\n")
        } else {
            format!("{path}\n")
        };
        let last = n + 1 == f.hits.len() && !f.more;
        if !out.add(&row, if last { 0 } else { worst.len() }) {
            break;
        }
        shown += 1;
    }
    let left = f.hits.len() - shown;
    let next = from + shown;
    if left > 0 {
        out.add(
            &format!("{left} more. Call again with after = {next} to go on.\n"),
            0,
        );
    } else if f.more {
        let m = format!(
            "More than {} names. Call again with after = {next} to go on, or narrow the query.\n",
            thousands(NAMES_LIMIT as u64)
        );
        out.add(&m, 0);
    }
    out.buf
}
