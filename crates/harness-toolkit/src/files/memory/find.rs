// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The search walk of [`MemoryFs`]: entries in byte order of their paths,
//! never into version-control metadata, ignored folders or links to
//! folders; content modes skip files that are not text, too large or
//! secret-like; the walk stops at its entry or time limit (time is
//! virtual: a cost per entry), can yield, and counts what it visited.

use super::super::glob::Glob;
use super::super::ignore::{Ignore, IGNORE_FILES, IGNORE_MAX};
use super::super::kinds::{kind_of, Kind};
use super::super::lines::{matching_lines, matching_lines_by};
use super::super::pattern::Pattern;
use super::super::protect::VCS;
use super::super::secret::sensitive;
use super::super::{After, Findings, FsError, FsResult, Hit, Mode, Place, Query, Stop};
use super::window::{decode, WINDOW_MAX};
use super::{join, parent, under, MemoryFs, Node, State};
use harness_core::kits::files_errors as code;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

/// Pending once, then ready.
struct YieldOnce(bool);

impl Future for YieldOnce {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

/// Counts a walk dropped before its end.
struct Running<'a>(&'a MemoryFs, bool);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if !self.1 {
            self.0.state().dropped += 1;
        }
    }
}

/// What lines match: plain text without case, or a pattern.
enum Matcher {
    Names,
    Wild(Glob),
    Text(String),
    Regex(Pattern),
}

fn bad(e: super::super::glob::BadPattern) -> FsError {
    FsError::new(code::BAD_PATTERN, e.message())
}

/// One entry to visit: its path in the folder, what it is, its time.
type Seen = (String, Node, i64);

/// The walk's knobs: entries, seconds, cost per entry, yield every.
type Knobs = (u64, u32, u64, usize);

/// What [`MemoryFs::prepare`] takes: the root, the entries, the rules.
type Prepared = (String, Vec<Seen>, Vec<Ignore>, Knobs);

impl MemoryFs {
    /// Everything the walk needs, taken under the lock once.
    fn prepare(&self, at: &Place) -> FsResult<Prepared> {
        let s = self.state();
        let root = Self::locate(&s, at)?;
        let node = Self::node(&s, &at.folder, &root).ok_or_else(|| Self::missing(at))?;
        let time = |s: &State, p: &str| {
            let key = (at.folder.clone(), p.to_owned());
            s.mtimes.get(&key).map_or(s.clock, |m| *m as i64)
        };
        let resolved = |n: &Node| match n {
            // A link to a file inside the folder is searched as that file.
            Node::Link(Some((f, to))) if *f == at.folder => {
                match s.nodes.get(&(f.clone(), to.clone())) {
                    Some(Node::File(b)) => Node::File(b.clone()),
                    _ => n.clone(),
                }
            }
            other => other.clone(),
        };
        let entries: Vec<Seen> = match node {
            Node::Dir => s
                .nodes
                .iter()
                .filter(|((f, p), _)| *f == at.folder && *p != root && under(p, &root))
                .map(|((_, p), n)| (p.clone(), resolved(n), time(&s, p)))
                .collect(),
            n => vec![(root.clone(), resolved(&n), time(&s, &root))],
        };
        let mut rules = Vec::new();
        for ((f, p), n) in &s.nodes {
            let name = p.rsplit('/').next().unwrap_or(p);
            if let (true, Some(i), Node::File(b)) = (
                *f == at.folder,
                IGNORE_FILES.iter().position(|x| *x == name),
                n,
            ) {
                if b.len() <= IGNORE_MAX {
                    let text = String::from_utf8_lossy(b);
                    rules.push((parent(p).to_owned(), i, Ignore::parse(parent(p), &text)));
                }
            }
        }
        // From the root down; `.gitignore` before `.ignore` in a folder.
        rules.sort_by_key(|r| {
            (
                if r.0.is_empty() {
                    0
                } else {
                    1 + r.0.matches('/').count()
                },
                r.1,
            )
        });
        let w = &s.walk;
        let knobs = (w.entries, w.seconds, w.cost_ms, w.yield_every);
        Ok((
            root,
            entries,
            rules.into_iter().map(|r| r.2).collect(),
            knobs,
        ))
    }

    /// Search under a folder, or in one file.
    pub(super) async fn find_now(&self, at: &Place, q: &Query<'_>) -> FsResult<Findings> {
        let matcher = match q.mode {
            Mode::Names => Matcher::Names,
            Mode::Wildcard => Matcher::Wild(Glob::compile(q.query).map_err(bad)?),
            Mode::Text => Matcher::Text(q.query.to_lowercase()),
            Mode::Regex => Matcher::Regex(Pattern::compile(q.query).map_err(bad)?),
        };
        let only = q.only.map(Glob::compile).transpose().map_err(bad)?;
        let (root, entries, rules, (limit, seconds, cost, every)) = self.prepare(at)?;
        let mut guard = Running(self, false);
        let mut out = Findings::default();
        let mut ranked: Vec<(i64, Hit)> = Vec::new();
        let mut skip: Vec<String> = Vec::new();
        let mut elapsed = 0u64;
        for (path, node, modified) in entries {
            if skip.iter().any(|s| under(&path, s)) {
                continue;
            }
            let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            let dir = matches!(node, Node::Dir);
            let ignored = path != root
                && rules.iter().fold(None, |d, r| r.decide(&path, dir).or(d)) == Some(true);
            if VCS.contains(&name.to_lowercase().as_str()) || ignored {
                skip.push(path);
                continue;
            }
            if out.entries >= limit {
                out.stopped = Some(Stop::Entries);
                break;
            }
            if elapsed >= u64::from(seconds) * 1000 {
                out.stopped = Some(Stop::Time);
                break;
            }
            out.entries += 1;
            elapsed += cost;
            self.state().visited += 1;
            if every > 0 && out.entries % every as u64 == 0 {
                YieldOnce(false).await;
            }
            if let Node::Link(_) = node {
                skip.push(path);
                continue;
            }
            let hit = |line| Hit {
                path: path.clone(),
                dir,
                line,
            };
            match &matcher {
                Matcher::Names => {
                    if let Some(score) = score(&name, q.query) {
                        ranked.push((i64::from(score), hit(None)));
                    }
                }
                Matcher::Wild(g) => {
                    let inside = path
                        .strip_prefix(&root)
                        .unwrap_or(&path)
                        .trim_start_matches('/');
                    if g.matches(inside) {
                        ranked.push((modified, hit(None)));
                    }
                }
                Matcher::Text(_) | Matcher::Regex(_) if dir => {}
                Matcher::Text(_) | Matcher::Regex(_) => {
                    if only.as_ref().is_some_and(|g| !g.matches(&name)) {
                        continue;
                    }
                    let Some(text) = self.content(at, &path, &node, &mut out) else {
                        continue;
                    };
                    let lines = match &matcher {
                        Matcher::Regex(p) => matching_lines_by(&text, &|l: &str| p.find(l)),
                        Matcher::Text(n) => matching_lines(&text, n),
                        _ => Vec::new(),
                    };
                    for l in lines {
                        ranked.push((0, hit(Some(l))));
                    }
                }
            }
        }
        out.seconds = u32::try_from(elapsed / 1000).unwrap_or(u32::MAX);
        guard.1 = true;
        if q.mode != Mode::Text && q.mode != Mode::Regex {
            ranked.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.path.cmp(&y.path)));
        }
        let mut hits: Vec<Hit> = ranked.into_iter().map(|(_, h)| h).collect();
        match &q.after {
            Some(After::Count(n)) => {
                hits.drain(..(*n).min(hits.len()));
            }
            Some(After::Hit { path, line }) => hits.retain(|h| {
                let l = h.line.as_ref().map_or(0, |l| l.0);
                (h.path.as_str(), l) > (path.as_str(), *line)
            }),
            None => {}
        }
        out.more = hits.len() > q.limit;
        hits.truncate(q.limit);
        out.hits = hits;
        Ok(out)
    }

    /// A file's text for a content search, or `None` with the skip counted.
    fn content(&self, at: &Place, path: &str, node: &Node, out: &mut Findings) -> Option<String> {
        let skipped = &mut out.skipped;
        if sensitive(path) {
            skipped.secret += 1;
            return None;
        }
        if matches!(
            kind_of(path),
            Kind::Image(_) | Kind::Binary(_) | Kind::Document(_)
        ) {
            skipped.not_text += 1;
            return None;
        }
        let bytes = match node {
            Node::File(b) if b.len() as u64 > WINDOW_MAX => None,
            Node::Hollow(n) if *n > WINDOW_MAX => None,
            Node::File(b) => Some(b),
            _ => {
                skipped.not_text += 1;
                return None;
            }
        };
        let Some(bytes) = bytes else {
            skipped.too_large += 1;
            return None;
        };
        self.state().opened.push(join(&at.folder, path));
        match decode(bytes) {
            Ok((text, _)) => Some(text),
            Err(()) => {
                skipped.not_text += 1;
                None
            }
        }
    }
}

/// A forgiving name match: every character of `query`, in order, without
/// case. More when the characters run together and start early; `None`
/// when they are not all there.
pub(super) fn score(name: &str, query: &str) -> Option<u32> {
    in_order(name, query).or_else(|| slip(name, query).then_some(1))
}

/// Whether `query` is a slip of the name's stem: two letters swapped, one
/// missing, extra or wrong (one more for every five letters).
fn slip(name: &str, query: &str) -> bool {
    let low = name.to_lowercase();
    let stem: Vec<char> = low
        .rsplit_once('.')
        .map_or(low.as_str(), |(s, _)| s)
        .chars()
        .collect();
    let q: Vec<char> = query
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if q.is_empty() {
        return false;
    }
    let (n, m) = (q.len(), stem.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(q[i - 1] != stem[j - 1]);
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && q[i - 1] == stem[j - 2] && q[i - 2] == stem[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[n][m] <= 1 + n / 5
}

fn in_order(name: &str, query: &str) -> Option<u32> {
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let mut at = 0;
    let (mut score, mut last): (u32, Option<usize>) = (0, None);
    for q in query.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let i = (at..name.len()).find(|&i| name[i] == q)?;
        score += if last == Some(i.wrapping_sub(1)) {
            8
        } else {
            1
        };
        if i == 0 {
            score += 4;
        }
        last = Some(i);
        at = i + 1;
    }
    Some(score)
}
