// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kept results: the whole text of a result that was cut, kept per
//! session behind [`ResultStore`] and read back a part at a time with
//! `result_read` (`docs/tools.md`).

use crate::parts::parts;
use crate::ToolCtx;
use harness_core::future::BoxFuture;
use harness_core::*;

pub mod contract;
mod memory;
mod tool;

pub use memory::MemoryResults;
pub use tool::ResultRead;

/// The most kept for one result, in bytes.
pub const RESULT_MAX: usize = 4 * 1024 * 1024;
/// The most kept for one session.
pub const SESSION_MAX: usize = 64 * 1024 * 1024;
/// Bytes of a part header held back from the cap.
pub const HEADER_ROOM: usize = 64;
/// The cap of `result_read` in a session with no result cap.
pub const READ_CAP: usize = 8_192;
/// A matching line is shown cut to this many bytes.
const LINE_MAX: usize = 200;

/// Why a kept result could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptError {
    /// No kept result with that call id in this session or a linked
    /// parent. Also the answer for another session's call.
    Unknown,
    /// It was dropped for the session's size limit.
    Gone,
    /// The store failed.
    Failed(String),
}

/// Keeps the whole text of results that were cut. The engine implements
/// it; text lives and dies with its session.
pub trait ResultStore: Send + Sync {
    /// Keeps `text` (its first `RESULT_MAX` bytes, cut on a character
    /// boundary) and returns the bytes kept. Drops the session's oldest
    /// kept results first when `SESSION_MAX` would be passed.
    fn put<'a>(
        &'a self,
        session: &'a SessionId,
        call: &'a CallId,
        text: &'a str,
    ) -> BoxFuture<'a, Result<usize, KeptError>>;
    /// The whole kept text.
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        call: &'a CallId,
    ) -> BoxFuture<'a, Result<String, KeptError>>;
    /// A fork: `child` may read what `parent` kept for `calls`, the calls
    /// its history holds up to the fork point, and nothing kept for a
    /// later one.
    fn link<'a>(
        &'a self,
        parent: &'a SessionId,
        child: &'a SessionId,
        calls: &'a [CallId],
    ) -> BoxFuture<'a, ()>;
    /// Deletes everything kept for the sessions, and their links.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()>;
}

/// `text` cut to at most `max` bytes on a character boundary.
pub(crate) fn head(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// For a kit tool that pages its own long text: `text` when it fits the
/// call's result cap; else it is kept, and part 1 (cut at a line end) is
/// returned followed by the line `part 1 of N; kept as call <id>; use
/// result_read`. When keeping fails, part 1 ends `part 1 of N`.
pub fn fit<'a>(store: &'a dyn ResultStore, cx: &'a ToolCtx, text: String) -> BoxFuture<'a, String> {
    Box::pin(async move {
        let cap = cx.result_cap.unwrap_or(READ_CAP);
        if text.len() <= cap {
            return text;
        }
        let budget = cap.saturating_sub(HEADER_ROOM).max(1);
        let all = parts(&text, budget);
        let n = all.len();
        let first = all[0].trim_end_matches('\n').to_owned();
        match store.put(&cx.session, &cx.call, &text).await {
            Ok(_) => format!(
                "{first}\npart 1 of {n}; kept as call {}; use result_read",
                cx.call
            ),
            Err(_) => format!("{first}\npart 1 of {n}"),
        }
    })
}

/// One part with its header, `call <id>, part P of N, bytes A-B of T`.
/// `Err(n)`: `part` is not one of the n parts.
pub fn read_part(call: &CallId, text: &str, cap: usize, part: usize) -> Result<String, usize> {
    let budget = cap.saturating_sub(HEADER_ROOM).max(1);
    let all = parts(text, budget);
    let n = all.len();
    if part == 0 || part > n {
        return Err(n);
    }
    let start: usize = all[..part - 1].iter().map(|p| p.len()).sum();
    let body = all[part - 1];
    let end = (start + body.len()).saturating_sub(1);
    let total = text.len();
    let body = body.strip_suffix('\n').unwrap_or(body);
    Ok(format!(
        "call {call}, part {part} of {n}, bytes {start}-{end} of {total}\n{body}"
    ))
}

/// Lines that contain `find`, without regard to letter case, as `line N:
/// <line cut to 200 bytes>`, paged to `cap`. When matches remain the last
/// line is `M more matches; give part P+1`. `Err(n)`: past the n parts.
pub fn find_lines(text: &str, find: &str, cap: usize, part: usize) -> Result<String, usize> {
    let needle = find.to_lowercase();
    let hits: Vec<String> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| l.to_lowercase().contains(&needle))
        .map(|(i, l)| format!("line {}: {}", i + 1, head(l, LINE_MAX)))
        .collect();
    let budget = cap.saturating_sub(HEADER_ROOM).max(1);
    let mut pages: Vec<(usize, usize)> = Vec::new();
    let (mut from, mut used) = (0, 0);
    for (i, h) in hits.iter().enumerate() {
        if used > 0 && used + h.len() + 1 > budget {
            pages.push((from, i));
            from = i;
            used = 0;
        }
        used += h.len() + 1;
    }
    pages.push((from, hits.len()));
    let n = pages.len();
    if part == 0 || part > n {
        return Err(n);
    }
    let (a, b) = pages[part - 1];
    let mut out = hits[a..b].join("\n");
    if b < hits.len() {
        out.push_str(&format!(
            "\n{} more matches; give part {}",
            hits.len() - b,
            part + 1
        ));
    }
    Ok(out)
}
