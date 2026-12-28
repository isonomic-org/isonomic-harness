// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory tools: `memory_search`, `memory_write` and `memory_forget`.
//! Each reads private data and runs serially. A result holds references,
//! never a memory's text (the request resolves them for the model); a
//! change is recorded as a `memory` event right after its result.
//!
//! The host checks every call again as it runs, in the rules' order
//! (`harness_policy::memory`), with the grant as it is then: memory on and
//! the tool offered, the place writable, the session not having read
//! memory it may not change, the evidence, the never-store detectors and
//! the sensitive categories; the store holds the limits. Every refusal
//! names its reason and never the value.

use crate::recall::{Recall, SessionMemory};
use crate::traits::ScopeResolver;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_memory::sensitive::explicit_request;
use harness_memory::{Origin, Source, Write};
use harness_policy::memory::{
    check_evidence, check_never_store, codes, read_change, Change, MemoryAccess, Refusal, FORGET,
    SEARCH, WRITE,
};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

fn field(kind: &str, description: &str) -> Value {
    Value::object([
        ("type", Value::from(kind)),
        ("description", Value::from(description)),
    ])
}

fn schema(fields: Vec<(&str, Value)>, required: &[&str]) -> Value {
    Value::object([
        ("type", Value::from("object")),
        ("properties", Value::object(fields)),
        ("required", Value::from(required.to_vec())),
    ])
}

/// The spec of a memory tool, by name.
pub fn memory_spec(name: &str) -> Option<ToolSpec> {
    let scope = || {
        field(
            "string",
            "user, app or agent; every scope you may read when left out",
        )
    };
    let (description, input_schema) = match name {
        SEARCH => (
            "Find saved memories by words. Each result shows the memory's id and text.",
            schema(
                vec![
                    ("query", field("string", "Words the memory holds")),
                    ("scope", scope()),
                    ("limit", field("integer", "The most results")),
                ],
                &["query"],
            ),
        ),
        WRITE => (
            "Save what the person asked you to remember, with their words as evidence. The same text again makes a new revision.",
            schema(
                vec![
                    ("text", field("string", "The memory, one short sentence")),
                    ("kind", field("string", "fact, preference, instruction or note")),
                    ("scope", field("string", "user (the default), app or agent")),
                    ("container", field("string", "Part of the app's memory, such as a project")),
                    (
                        "evidence",
                        Value::object([
                            ("type", Value::from("object")),
                            (
                                "properties",
                                Value::object([
                                    ("seq", field("integer", "The seq of the person's message")),
                                    ("span", field("string", "Their words that say this, copied exactly")),
                                ]),
                            ),
                        ]),
                    ),
                    ("replaces", field("string", "The id of a memory this one revises")),
                ],
                // Evidence is checked by the memory rules, which say
                // what is wrong in words.
                &["text"],
            ),
        ),
        FORGET => (
            "Forget a memory: delete it with every revision.",
            schema(
                vec![("memory_id", field("string", "The memory's id, like mem_0001"))],
                &["memory_id"],
            ),
        ),
        _ => return None,
    };
    Some(ToolSpec {
        name: name.into(),
        description: description.into(),
        input_schema,
        kind: ToolKind::Engine,
        effects: vec![Effect::ReadsPrivateData],
        concurrency: Concurrency::Serial,
        scope: None,
    })
}

/// The three memory tools over the host's memory.
pub(crate) fn tools(recall: &Arc<Recall>, scopes: &Arc<dyn ScopeResolver>) -> Vec<Arc<dyn Tool>> {
    [SEARCH, WRITE, FORGET]
        .into_iter()
        .map(|name| {
            Arc::new(MemoryTool {
                name,
                recall: recall.clone(),
                scopes: scopes.clone(),
            }) as Arc<dyn Tool>
        })
        .collect()
}

struct MemoryTool {
    name: &'static str,
    recall: Arc<Recall>,
    scopes: Arc<dyn ScopeResolver>,
}

fn refused(r: Refusal) -> ToolOutput {
    ToolOutput::Done(ToolDone::error(r.code, &r.message))
}

fn failed(e: harness_memory::MemoryError) -> ToolOutput {
    ToolOutput::Done(ToolDone::error(e.code, &e.message))
}

fn off() -> ToolOutput {
    refused(Refusal {
        code: codes::OFF,
        message: "Memory is off for this session.".into(),
    })
}

fn text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    let s = input.get(key).and_then(Value::as_str).map(str::trim);
    s.filter(|s| !s.is_empty())
}

fn not_found(id: &MemoryId) -> ToolOutput {
    let msg = format!("There is no memory {id}.");
    ToolOutput::Done(ToolDone::error(harness_memory::errors::NOT_FOUND, &msg))
}

impl Tool for MemoryTool {
    fn spec(&self) -> ToolSpec {
        memory_spec(self.name).expect("a memory tool")
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(memory) = self.recall.session(&cx.session) else {
                return off();
            };
            let Some(access) = memory.access(self.scopes.memory_grant(&memory.app)) else {
                return off();
            };
            if !access.tools.iter().any(|t| t == self.name) {
                return off();
            }
            match self.name {
                SEARCH => self.search(input, cx, &access).await,
                _ => self.change(input, cx, &memory, &access).await,
            }
        })
    }
}

impl MemoryTool {
    async fn search(&self, input: &Value, cx: &ToolCtx, access: &MemoryAccess) -> ToolOutput {
        let Some(query) = text(input, "query") else {
            let msg = "query is the words to look for.";
            return refused(Refusal {
                code: codes::INPUT,
                message: msg.into(),
            });
        };
        let places: Vec<_> = match text(input, "scope") {
            None => access.read.clone(),
            Some(s) => {
                let want = match s {
                    "user" => MemoryScope::User,
                    "app" => MemoryScope::App,
                    "agent" => MemoryScope::Agent,
                    _ => {
                        let msg = "scope is user, app or agent.";
                        return refused(Refusal {
                            code: codes::INPUT,
                            message: msg.into(),
                        });
                    }
                };
                access
                    .read
                    .iter()
                    .filter(|p| p.scope == want)
                    .cloned()
                    .collect()
            }
        };
        let asked = match input.get("limit") {
            Some(Value::Number(Number::Unsigned(n))) => usize::try_from(*n).unwrap_or(usize::MAX),
            _ => access.search_limit,
        };
        let limit = asked.clamp(1, access.search_limit.max(1));
        let store = self.recall.store();
        let found = store.search(query, &places, limit).await;
        let ids: Vec<MemoryId> = found.iter().map(|m| m.reference.id.clone()).collect();
        store.touch(&ids, cx.now).await;
        if found.iter().any(|m| !access.writes(&m.place)) {
            self.recall.read_shared(&cx.session);
        }
        let head = match found.len() {
            0 => "No memory matches.".to_owned(),
            1 => "1 memory matches:".to_owned(),
            n => format!("{n} memories match:"),
        };
        let mut done = ToolDone::ok(head);
        done.content
            .extend(found.into_iter().map(|m| Block::MemoryRef(m.reference)));
        ToolOutput::Done(done)
    }

    /// Whether a memory the session read before the host last started is
    /// one it may not change: a memory gone since counts, as its place is
    /// no longer known. Checked once per start.
    async fn read_before(
        &self,
        cx: &ToolCtx,
        memory: &SessionMemory,
        access: &MemoryAccess,
    ) -> bool {
        if memory.seen.is_empty() {
            return false;
        }
        let store = self.recall.store();
        let mut shared = false;
        for id in &memory.seen {
            let place = store.revisions(id).await.pop().map(|m| m.place);
            if !place.is_some_and(|p| access.writes(&p)) {
                shared = true;
                break;
            }
        }
        if shared {
            self.recall.read_shared(&cx.session);
        }
        self.recall.checked(&cx.session);
        shared
    }

    async fn change(
        &self,
        input: &Value,
        cx: &ToolCtx,
        memory: &SessionMemory,
        access: &MemoryAccess,
    ) -> ToolOutput {
        let change = match read_change(self.name, input, access) {
            Ok(c) => c,
            Err(r) => return refused(r),
        };
        let store = self.recall.store();
        // The memory a change names must be one the session may change;
        // another app's answers as not there.
        let named = match &change {
            Change::Forget(id) => Some(id.clone()),
            Change::Write(w) => w.replaces.clone(),
        };
        let mut scope = None;
        if let Some(id) = &named {
            let Some(current) = store.revisions(id).await.pop() else {
                return not_found(id);
            };
            if !access.reads(&current.place) {
                return not_found(id);
            }
            if !access.writes(&current.place) {
                return refused(Refusal {
                    code: codes::SCOPE,
                    message: "This session may not change that memory.".into(),
                });
            }
            scope = Some(current.place.scope.clone());
        }
        if memory.read_shared || self.read_before(cx, memory, access).await {
            let msg = "This session read memory it may not change, so it changes none.";
            return refused(Refusal {
                code: codes::READ_SHARED,
                message: msg.into(),
            });
        }
        let w = match change {
            Change::Forget(id) => {
                return match store.delete(&id).await {
                    Ok(reference) => {
                        let mut done = ToolDone::ok("Forgotten.");
                        done.memory.push(MemoryEvent {
                            op: MemoryOp::Deleted,
                            reference,
                            scope: scope.unwrap_or(MemoryScope::User),
                            evidence_seq: None,
                        });
                        ToolOutput::Done(done)
                    }
                    Err(e) => failed(e),
                };
            }
            Change::Write(w) => w,
        };
        let seq = match check_evidence(&w, &cx.session, &memory.said) {
            Ok(seq) => seq,
            Err(r) => return refused(r),
        };
        if let Err(r) = check_never_store(&w.text) {
            return refused(r);
        }
        let mut sensitive = false;
        if let Some(category) = self.recall.classifier().classify(&w.text).await {
            let asked = w
                .evidence
                .as_ref()
                .is_some_and(|e| explicit_request(&e.span));
            if !asked {
                let msg = format!(
                    "This is about {}: it is saved only when the person asks you to remember it.",
                    category.as_str()
                );
                return refused(Refusal {
                    code: codes::SENSITIVE,
                    message: msg,
                });
            }
            sensitive = true;
        }
        let write = Write {
            place: w.place.clone(),
            text: w.text.clone(),
            kind: w.kind,
            replaces: w.replaces.clone(),
            sensitive,
            origin: Origin::Model,
            source: seq.map(|seq| Source {
                session: cx.session.clone(),
                seq,
            }),
            at: cx.now,
            tainted: false,
        };
        match store.save(write).await {
            Ok(saved) => {
                let r = saved.memory.reference;
                let said = match saved.op {
                    MemoryOp::Created => "Saved.".to_owned(),
                    _ => format!("Saved as revision {}.", r.revision),
                };
                let mut done = ToolDone::ok(said);
                done.content.push(Block::MemoryRef(r.clone()));
                done.memory.push(MemoryEvent {
                    op: saved.op,
                    reference: r,
                    scope: w.place.scope,
                    evidence_seq: seq,
                });
                ToolOutput::Done(done)
            }
            Err(e) => failed(e),
        }
    }
}
