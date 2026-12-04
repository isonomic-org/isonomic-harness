// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kb_search`, `kb_read` and `kb_write` over one [`KnowledgeBase`].

use super::{codes, DocWrite, KnowledgeBase};
use crate::engine;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The most hits `kb_search` returns; 8 when the model names none.
pub const MAX_HITS: usize = 20;
const DEFAULT_HITS: usize = 8;

/// The most bytes of one `kb_read` page, unless the session's result cap
/// is smaller.
pub const RESULT_CAP: usize = 16_000;

/// `kb_search`.
pub struct SearchDocs(Arc<dyn KnowledgeBase>);
/// `kb_read`.
pub struct ReadDoc(Arc<dyn KnowledgeBase>);
/// `kb_write`.
pub struct WriteDoc(Arc<dyn KnowledgeBase>);

/// The three tools over one service, ready to register.
pub fn kb_tools(service: Arc<dyn KnowledgeBase>) -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(SearchDocs(Arc::clone(&service))),
        Arc::new(ReadDoc(Arc::clone(&service))),
        Arc::new(WriteDoc(service)),
    ]
}

/// An object schema whose fields carry a type and a description.
fn fields(props: &[(&str, &str, &str)], required: &[&str]) -> Value {
    let field = |t: &str, d: &str| {
        Value::object([("type", Value::from(t)), ("description", Value::from(d))])
    };
    Value::object([
        ("type", Value::from("object")),
        (
            "properties",
            Value::object(props.iter().map(|(k, t, d)| (*k, field(t, d)))),
        ),
        ("required", Value::from(required.to_vec())),
    ])
}

fn reads(name: &str, description: &str, input_schema: Value) -> ToolSpec {
    let mut spec = engine(name, description, input_schema);
    spec.effects = vec![Effect::ReadsPrivateData, Effect::IngestsUntrustedContent];
    spec.concurrency = Concurrency::Parallel;
    spec
}

fn text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// A positive whole number, `Err` when present but not one.
fn count(input: &Value, key: &str) -> Result<Option<u64>, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(Number::Unsigned(n))) if *n > 0 => Ok(Some(*n)),
        Some(_) => Err(format!("`{key}` must be a whole number from 1.")),
    }
}

fn input_error(msg: &str) -> ToolOutput {
    ToolOutput::Done(ToolDone::error(codes::INPUT, msg))
}

fn failed(e: crate::services::ServiceError) -> ToolOutput {
    ToolOutput::Done(ToolDone::error(&e.code, &e.message))
}

impl Tool for SearchDocs {
    fn spec(&self) -> ToolSpec {
        reads(
            "kb_search",
            "Search the knowledge base for documents that contain all the words. \
             Each hit has the document's id, title, version and a snippet; read one with kb_read.",
            fields(
                &[
                    ("query", "string", "Plain words to find"),
                    (
                        "limit",
                        "integer",
                        "How many hits at most, 1 to 20; 8 when left out",
                    ),
                ],
                &["query"],
            ),
        )
    }

    fn offered(&self, app: &AppId) -> bool {
        self.0.offered(app)
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(query) = text(input, "query") else {
                return input_error("kb_search needs a `query`.");
            };
            let limit = match count(input, "limit") {
                Ok(n) => n.map_or(DEFAULT_HITS, |n| (n as usize).min(MAX_HITS)),
                Err(msg) => return input_error(&msg),
            };
            let hits = match self.0.search(&cx.app, query, limit).await {
                Ok(hits) => hits,
                Err(e) => return failed(e),
            };
            if hits.is_empty() {
                return ToolOutput::Done(ToolDone::ok(format!("No document matches {query:?}.")));
            }
            let hits = hits
                .into_iter()
                .take(limit)
                .map(|h| {
                    Value::object([
                        ("doc", Value::from(h.doc)),
                        ("title", Value::from(h.title)),
                        ("version", Value::from(h.version)),
                        ("snippet", Value::from(h.snippet)),
                    ])
                })
                .collect();
            ToolOutput::Done(ToolDone::json(Value::Array(hits)))
        })
    }
}

/// One page of `markdown` from line `from` (1-based), at most `lines`
/// lines and `cap` bytes, always at least one line (cut when it alone is
/// over the cap). Returns the page, the last line shown and the count.
fn page(markdown: &str, from: usize, lines: usize, cap: usize) -> (String, usize, usize) {
    let all: Vec<&str> = markdown.lines().collect();
    let mut out = String::new();
    let mut last = from - 1;
    for line in all.iter().skip(from - 1).take(lines) {
        if last >= from && out.len() + line.len() + 1 > cap {
            break;
        }
        if line.len() + 1 > cap {
            let mut end = cap.saturating_sub(1);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            out.push_str(&line[..end]);
            out.push_str("…\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
        last += 1;
    }
    (out, last, all.len())
}

impl Tool for ReadDoc {
    fn spec(&self) -> ToolSpec {
        reads(
            "kb_read",
            "Read a knowledge base document as Markdown, as much as fits. The header \
             gives its version, which lines are shown and where to go on.",
            fields(
                &[
                    ("doc", "string", "The document's id, from kb_search"),
                    ("from_line", "integer", "First line to show, from 1"),
                    ("lines", "integer", "How many lines to show at most"),
                ],
                &["doc"],
            ),
        )
    }

    fn offered(&self, app: &AppId) -> bool {
        self.0.offered(app)
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(doc) = text(input, "doc") else {
                return input_error("kb_read needs a `doc` id.");
            };
            let (from, lines) = match (count(input, "from_line"), count(input, "lines")) {
                (Ok(f), Ok(l)) => (
                    f.map_or(1, |n| n as usize),
                    l.map_or(usize::MAX, |n| n as usize),
                ),
                (Err(msg), _) | (_, Err(msg)) => return input_error(&msg),
            };
            let shadow = match self.0.read(&cx.app, doc).await {
                Ok(s) => s,
                Err(e) => return failed(e),
            };
            let cap = cx.result_cap.unwrap_or(RESULT_CAP).clamp(1024, RESULT_CAP);
            let (body, last, total) = page(&shadow.markdown, from, lines, cap);
            let title = &shadow.title;
            let head = if total == 0 {
                format!("[{doc} {title:?}, version {}: empty]\n", shadow.version)
            } else if from > total {
                let msg = format!("{doc} has {total} lines; from_line {from} is past its end.");
                return input_error(&msg);
            } else if last < total {
                format!(
                    "[{doc} {title:?}, version {}: lines {from}-{last} of {total}; \
                     go on with from_line {}]\n",
                    shadow.version,
                    last + 1
                )
            } else {
                format!(
                    "[{doc} {title:?}, version {}: lines {from}-{last} of {total}]\n",
                    shadow.version
                )
            };
            ToolOutput::Done(ToolDone::ok(head + &body))
        })
    }
}

impl Tool for WriteDoc {
    fn spec(&self) -> ToolSpec {
        let mut spec = engine(
            "kb_write",
            "Create a knowledge base document from Markdown, or replace a document's \
             whole text. To update, give its id and the version you read; if it changed \
             since, read it again. The person is asked first.",
            fields(
                &[
                    (
                        "doc",
                        "string",
                        "The document to update; leave out to create one",
                    ),
                    (
                        "title",
                        "string",
                        "The title: needed to create; on an update, a new title",
                    ),
                    ("markdown", "string", "The whole text, as Markdown"),
                    (
                        "base_version",
                        "integer",
                        "For an update, the version you read",
                    ),
                ],
                &["markdown"],
            ),
        );
        spec.effects = vec![Effect::ModifiesData];
        spec
    }

    fn offered(&self, app: &AppId) -> bool {
        self.0.offered(app)
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(markdown) = input.get("markdown").and_then(Value::as_str) else {
                return input_error("kb_write needs the `markdown` text.");
            };
            let doc = text(input, "doc").map(str::to_owned);
            let title = text(input, "title").map(str::to_owned);
            let base_version = match count(input, "base_version") {
                Ok(v) => v,
                Err(msg) => return input_error(&msg),
            };
            match (&doc, &title, base_version) {
                (None, None, _) => return input_error("A new document needs a `title`."),
                (None, Some(_), Some(_)) => {
                    return input_error("`base_version` is for an update: give the `doc` too.")
                }
                (Some(_), _, None) => {
                    return input_error(
                        "An update needs `base_version`, the version you read with kb_read.",
                    )
                }
                _ => {}
            }
            let write = DocWrite {
                session: cx.session.clone(),
                call: cx.call.clone(),
                doc,
                title,
                markdown: markdown.to_owned(),
                base_version,
            };
            let made = match self.0.write(&cx.app, write).await {
                Ok(r) => r,
                Err(e) => return failed(e),
            };
            let fact = |extra: Vec<(&str, Value)>| {
                let mut pairs = vec![
                    ("doc", Value::from(made.doc.as_str())),
                    ("version", Value::from(made.version)),
                    ("created", Value::Bool(made.created)),
                ];
                pairs.extend(extra);
                Value::object(pairs)
            };
            let mut done = ToolDone::json(fact(vec![("title", Value::from(made.title.as_str()))]));
            done.meta = Some(fact(Vec::new()));
            ToolOutput::Done(done)
        })
    }
}
