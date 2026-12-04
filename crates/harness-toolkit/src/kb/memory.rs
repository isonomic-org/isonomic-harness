// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`MemoryKb`]: an in-memory knowledge base, per owner app.

use super::{codes, DocHit, DocRef, DocShadow, DocWrite, KbResult, KnowledgeBase};
use crate::services::ServiceError;
use harness_core::future::{ready, BoxFuture};
use harness_core::{AppId, CallId, SessionId};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

/// The most characters of a snippet.
const SNIPPET: usize = 160;

#[derive(Clone, Debug)]
struct Doc {
    title: String,
    version: u64,
    markdown: String,
}

/// Documents per owner, held in memory. Ids are `doc_0001` and up, per
/// owner. Every write is kept with its session and call, for tests.
#[derive(Debug, Default)]
pub struct MemoryKb {
    docs: Mutex<BTreeMap<AppId, BTreeMap<String, Doc>>>,
    writes: Mutex<Vec<(SessionId, CallId, String)>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn not_found(doc: &str) -> ServiceError {
    ServiceError::new(codes::NOT_FOUND, format!("There is no document {doc:?}."))
}

impl MemoryKb {
    /// Put a document as the person would, at version 1 or one more.
    pub fn put(&self, owner: &str, doc: &str, title: &str, markdown: &str) {
        let mut all = lock(&self.docs);
        let docs = all.entry(AppId::from(owner)).or_default();
        let version = docs.get(doc).map_or(1, |d| d.version + 1);
        docs.insert(
            doc.into(),
            Doc {
                title: title.into(),
                version,
                markdown: markdown.into(),
            },
        );
    }

    /// Every write the tools made: session, call and document.
    pub fn writes(&self) -> Vec<(SessionId, CallId, String)> {
        lock(&self.writes).clone()
    }
}

/// Lowercased words of a query.
fn terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| !t.is_empty())
        .collect()
}

/// The first line holding a term, cut to [`SNIPPET`] characters.
fn snippet(markdown: &str, terms: &[String]) -> String {
    let line = markdown
        .lines()
        .find(|l| {
            let l = l.to_lowercase();
            terms.iter().any(|t| l.contains(t.as_str()))
        })
        .or_else(|| markdown.lines().find(|l| !l.trim().is_empty()))
        .unwrap_or("")
        .trim();
    if line.chars().count() <= SNIPPET {
        return line.to_owned();
    }
    let mut cut: String = line.chars().take(SNIPPET).collect();
    cut.push('…');
    cut
}

impl KnowledgeBase for MemoryKb {
    fn offered(&self, owner: &AppId) -> bool {
        lock(&self.docs).contains_key(owner)
    }

    fn search(
        &self,
        owner: &AppId,
        query: &str,
        limit: usize,
    ) -> BoxFuture<'_, KbResult<Vec<DocHit>>> {
        let terms = terms(query);
        if terms.is_empty() {
            return ready(Err(ServiceError::new(
                codes::INPUT,
                "Search for some words.",
            )));
        }
        let all = lock(&self.docs);
        let mut scored: Vec<(usize, DocHit)> = Vec::new();
        for (id, d) in all.get(owner).into_iter().flatten() {
            let title = d.title.to_lowercase();
            let body = d.markdown.to_lowercase();
            if !terms
                .iter()
                .all(|t| title.contains(t.as_str()) || body.contains(t.as_str()))
            {
                continue;
            }
            let score = terms
                .iter()
                .map(|t| 2 * title.matches(t.as_str()).count() + body.matches(t.as_str()).count())
                .sum();
            scored.push((
                score,
                DocHit {
                    doc: id.clone(),
                    title: d.title.clone(),
                    snippet: snippet(&d.markdown, &terms),
                    version: d.version,
                },
            ));
        }
        // Best first; ties by id, which the map already sorted.
        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        ready(Ok(scored.into_iter().take(limit).map(|(_, h)| h).collect()))
    }

    fn read(&self, owner: &AppId, doc: &str) -> BoxFuture<'_, KbResult<DocShadow>> {
        let all = lock(&self.docs);
        ready(match all.get(owner).and_then(|docs| docs.get(doc)) {
            Some(d) => Ok(DocShadow {
                doc: doc.into(),
                title: d.title.clone(),
                version: d.version,
                markdown: d.markdown.clone(),
            }),
            None => Err(not_found(doc)),
        })
    }

    fn write(&self, owner: &AppId, write: DocWrite) -> BoxFuture<'_, KbResult<DocRef>> {
        ready(self.apply(owner, write))
    }
}

impl MemoryKb {
    fn apply(&self, owner: &AppId, w: DocWrite) -> KbResult<DocRef> {
        let mut all = lock(&self.docs);
        let made = match &w.doc {
            None => {
                let title = w
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| {
                        ServiceError::new(codes::INPUT, "A new document needs a title.")
                    })?;
                let docs = all.entry(owner.clone()).or_default();
                let id = (docs.len() + 1..)
                    .map(|n| format!("doc_{n:04}"))
                    .find(|id| !docs.contains_key(id))
                    .unwrap_or_default();
                let d = Doc {
                    title: title.into(),
                    version: 1,
                    markdown: w.markdown.clone(),
                };
                docs.insert(id.clone(), d);
                DocRef {
                    doc: id,
                    title: title.into(),
                    version: 1,
                    created: true,
                }
            }
            Some(id) => {
                let d = all
                    .get_mut(owner)
                    .and_then(|docs| docs.get_mut(id))
                    .ok_or_else(|| not_found(id))?;
                let Some(base) = w.base_version else {
                    return Err(ServiceError::new(
                        codes::INPUT,
                        "An update needs the version it was written over.",
                    ));
                };
                if base != d.version {
                    return Err(ServiceError::new(
                        codes::CONFLICT,
                        format!(
                            "The document is at version {}, not {base}: read it again and \
                             write over the new text.",
                            d.version
                        ),
                    ));
                }
                if let Some(t) = w.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                    d.title = t.into();
                }
                d.markdown = w.markdown.clone();
                d.version += 1;
                DocRef {
                    doc: id.clone(),
                    title: d.title.clone(),
                    version: d.version,
                    created: false,
                }
            }
        };
        lock(&self.writes).push((w.session, w.call, made.doc.clone()));
        Ok(made)
    }
}
