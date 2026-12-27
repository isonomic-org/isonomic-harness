// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first search of [`MemoryFs`], kept for one release beside
//! [`find`](super::find): names by a forgiving match, or lines by plain
//! text, under a folder, named as the folder was asked for.

use super::super::lines::matching_lines;
use super::super::{FsError, FsResult, Hit, Place};
use super::find::score;
use super::{join, under, MemoryFs, Node};
use harness_core::kits::files_errors as code;

impl MemoryFs {
    pub(super) fn search_now(&self, at: &Place, query: &str, text: bool) -> FsResult<Vec<Hit>> {
        let s = self.state();
        let root = Self::locate(&s, at)?;
        match Self::node(&s, &at.folder, &root) {
            Some(Node::Dir) => {}
            Some(_) => {
                return Err(FsError::new(
                    code::NOT_FOUND,
                    format!("{} is a file; search a folder.", at.logical()),
                ))
            }
            None => return Err(Self::missing(at)),
        }
        let mut ranked: Vec<(u32, Hit)> = Vec::new();
        let needle = query.to_lowercase();
        for ((f, p), n) in &s.nodes {
            let inside = Place {
                path: p.clone(),
                ..at.clone()
            };
            if *f != at.folder || p.is_empty() || !under(p, &root) || inside.in_vcs() {
                continue;
            }
            let rest = p[root.len()..].trim_start_matches('/');
            let shown = if rest.is_empty() {
                at.path.trim_start_matches('/').to_owned()
            } else {
                join(&at.path, rest).trim_start_matches('/').to_owned()
            };
            match (n, text) {
                (Node::File(body), true) if !body.contains(&0) => {
                    let Ok(body) = std::str::from_utf8(body) else {
                        continue;
                    };
                    for (number, piece) in matching_lines(body, &needle) {
                        let hit = Hit {
                            path: shown.clone(),
                            dir: false,
                            line: Some((number, piece)),
                        };
                        ranked.push((0, hit));
                    }
                }
                (Node::Link(_) | Node::Special, _) | (_, true) => {}
                (node, false) => {
                    let name = p.rsplit('/').next().unwrap_or(p);
                    if let Some(sc) = score(name, query) {
                        ranked.push((
                            sc,
                            Hit {
                                path: shown,
                                dir: matches!(node, Node::Dir),
                                line: None,
                            },
                        ));
                    }
                }
            }
        }
        ranked.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.path.cmp(&y.path)));
        Ok(ranked.into_iter().map(|(_, h)| h).collect())
    }
}
