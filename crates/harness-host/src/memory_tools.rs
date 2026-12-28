// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory tools: `memory_search`, `memory_write` and `memory_forget`.
//! Each reads private data and runs serially. A result holds references,
//! never a memory's text (the request fills them for the model); a change
//! is recorded as a `memory` event right after its result.
//!
//! The host checks every call again as it runs, in the rules' order
//! (`harness_policy::memory`), with the grant and the person's switches as
//! they are then: memory on and the tool offered, three failed saves in
//! the turn, the text, the never-store detectors on the text and the
//! quote, the evidence, the session not having read memory it may not
//! change, the sensitive categories, then the shelf's limits and
//! duplicates (`harness_memory::ops`). Every refusal names its reason and
//! never the value.

#[path = "memory_tools/resolve.rs"]
mod resolve;
#[path = "memory_tools/search.rs"]
mod search;

pub(crate) use resolve::answer;

use crate::recall::{Recall, SessionMemory};
use crate::traits::ScopeResolver;
use harness_core::access::Access;
use harness_core::future::BoxFuture;
use harness_core::kits::memory::memory_errors as codes;
use harness_core::*;
use harness_log::export::redact::KEPT_AS;
use harness_memory::ops::{self, scope_word, shelf, Refused, Wrote};
use harness_memory::policy::taint;
use harness_memory::sensitive::explicit_request;
use harness_memory::{Origin, Source, Write, FAILURES_PER_TURN};
use harness_policy::memory::{
    check_quote, check_write, codes as rules, read_change, Change, MemoryAccess, Refusal,
    WriteRequest, FORGET, SEARCH, WRITE,
};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

pub use harness_core::kits::memory::memory_spec;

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

fn refused(r: Refusal) -> ToolDone {
    ToolDone::error(r.code, &r.message)
}

/// The text a session without memory gets.
pub(crate) const OFF: &str = "Memory is off here. Go on without it.";

fn off() -> ToolDone {
    ToolDone::error(codes::OFF, OFF)
}

/// A refusal of `ops`, with a full shelf's listing as lines and references.
fn ops_refused(r: Refused) -> ToolDone {
    let mut done = ToolDone::error(r.code, &r.text);
    for (line, reference) in r.listed {
        done.content.push(Block::text(format!("\n{line}")));
        done.content.push(Block::MemoryRef(reference));
    }
    done
}

/// The meta of a change: `{"memory": {"op", "ref", "scope", "evidence_seq"}}`.
fn change_meta(event: &MemoryEvent) -> Value {
    let r = &event.reference;
    let reference = Value::object([
        ("id", Value::from(r.id.as_str())),
        ("revision", Value::from(u64::from(r.revision))),
        ("hash", Value::from(r.hash.as_str())),
    ]);
    let op = match event.op {
        MemoryOp::Created => "created",
        MemoryOp::Revised => "revised",
        _ => "deleted",
    };
    let mut fields = vec![
        ("op", Value::from(op)),
        ("ref", reference),
        ("scope", Value::from(scope_word(&event.scope))),
    ];
    if let Some(seq) = event.evidence_seq {
        fields.push(("evidence_seq", Value::from(seq)));
    }
    Value::object([("memory", Value::object(fields))])
}

fn changed(text: String, event: MemoryEvent) -> ToolDone {
    let mut done = ToolDone::ok(text);
    done.meta = Some(change_meta(&event));
    done.memory.push(event);
    done
}

impl Tool for MemoryTool {
    fn spec(&self) -> ToolSpec {
        memory_spec(self.name).expect("a memory tool")
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let (memory, access) = match self.gate(cx) {
                Ok(pair) => pair,
                Err(done) => return ToolOutput::Done(*done),
            };
            let done = match self.name {
                SEARCH => search::run(&self.recall, input, cx, &access).await,
                FORGET => self.forget(input, cx, &memory, &access).await,
                _ => self.write(input, cx, &memory, &access).await,
            };
            ToolOutput::Done(done)
        })
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            let (memory, access) = self.gate(cx).map_err(|d| *d)?;
            let write = match self.name {
                WRITE => Some(
                    self.checked_write(input, cx, &memory, &access)
                        .map_err(|d| *d)?
                        .0,
                ),
                _ => None,
            };
            let untrusted = self.recall.untrusted(&cx.session);
            Ok(resolve::access(
                self.name,
                input,
                write.as_ref(),
                &memory,
                untrusted,
            ))
        }))
    }
}

impl MemoryTool {
    /// The session's memory and what it may do, or `memory.off` when the
    /// session has none, the tool is not offered, or memory is not used
    /// for the session's model now (paused, or withheld from a remote
    /// model).
    fn gate(&self, cx: &ToolCtx) -> Result<(SessionMemory, MemoryAccess), Box<ToolDone>> {
        let memory = self
            .recall
            .session(&cx.session)
            .ok_or_else(|| Box::new(off()))?;
        let access = memory.access(self.scopes.memory_grant(&memory.app));
        let offered = access
            .as_ref()
            .is_some_and(|a| a.tools.iter().any(|t| t == self.name));
        let state = self.recall.state(&memory, access.as_ref(), &memory.model);
        match (access, offered, state) {
            (Some(access), true, MemoryPolicy::Used) => Ok((memory, access)),
            _ => Err(Box::new(off())),
        }
    }

    /// The checks of a write before the store, in order: the failures of
    /// the turn, the text and scope, the never-store detectors on the text
    /// and the quote, then the evidence.
    fn checked_write(
        &self,
        input: &Value,
        cx: &ToolCtx,
        memory: &SessionMemory,
        access: &MemoryAccess,
    ) -> Result<(WriteRequest, Option<Seq>), Box<ToolDone>> {
        if self.recall.failures(&cx.session) >= FAILURES_PER_TURN {
            let msg = "Not saved: three saves failed in this turn. Go on without saving.";
            return Err(Box::new(ToolDone::error(codes::TRY_LATER, msg)));
        }
        let boxed = |r| Box::new(refused(r));
        let w = match read_change(WRITE, input, access) {
            Ok(Change::Write(w)) => w,
            Ok(Change::Forget(_)) => return Err(Box::new(off())),
            Err(r) => return Err(boxed(r)),
        };
        check_write(&w).map_err(boxed)?;
        let said = harness_memory::evidence::said(&memory.said);
        let seq = check_quote(&w, &said).map_err(boxed)?;
        Ok((w, seq))
    }
}

impl MemoryTool {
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

    async fn may_change(
        &self,
        cx: &ToolCtx,
        memory: &SessionMemory,
        access: &MemoryAccess,
    ) -> bool {
        !(memory.read_shared || self.read_before(cx, memory, access).await)
    }

    async fn forget(
        &self,
        input: &Value,
        cx: &ToolCtx,
        memory: &SessionMemory,
        access: &MemoryAccess,
    ) -> ToolDone {
        let id = match read_change(FORGET, input, access) {
            Ok(Change::Forget(id)) => id,
            Ok(Change::Write(_)) => return off(),
            Err(r) => return refused(r),
        };
        if !self.may_change(cx, memory, access).await {
            return read_shared();
        }
        let mut shelves: Vec<_> = access.write.iter().map(shelf).collect();
        shelves.sort_by_key(|p| match p.scope {
            MemoryScope::User => 0,
            MemoryScope::Agent => 2,
            _ => 1,
        });
        shelves.dedup();
        match ops::forget(self.recall.store().as_ref(), &shelves, &id).await {
            Ok((reference, scope)) => {
                let text = format!("Forgot {}.", reference.id);
                let event = MemoryEvent {
                    op: MemoryOp::Deleted,
                    reference,
                    scope,
                    evidence_seq: None,
                };
                changed(text, event)
            }
            Err(r) => ops_refused(r),
        }
    }

    async fn write(
        &self,
        input: &Value,
        cx: &ToolCtx,
        memory: &SessionMemory,
        access: &MemoryAccess,
    ) -> ToolDone {
        let (w, seq) = match self.checked_write(input, cx, memory, access) {
            Ok(checked) => checked,
            Err(done) => return *done,
        };
        if !self.may_change(cx, memory, access).await {
            return read_shared();
        }
        let sensitive = match self.sensitive(&w).await {
            Ok(s) => s,
            Err(r) => return refused(r),
        };
        let untrusted = self.recall.untrusted(&cx.session);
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
            tainted: taint(&w.place.scope, untrusted, cx.approved),
        };
        let store = self.recall.store();
        let scope = w.place.scope.clone();
        let event = |op, reference| MemoryEvent {
            op,
            reference,
            scope: scope.clone(),
            evidence_seq: seq,
        };
        match ops::write(store.as_ref(), &write).await {
            Ok(Wrote::Saved {
                memory,
                kept,
                limit,
            }) => {
                let r = memory.reference();
                let text = format!(
                    "Saved {} ({}). {kept} of {limit} kept.",
                    r.id,
                    scope_word(&scope)
                );
                changed(text, event(MemoryOp::Created, r))
            }
            Ok(Wrote::Revised(memory)) => {
                let r = memory.reference();
                let text = format!("Revised {} (revision {}).", r.id, r.revision);
                changed(text, event(MemoryOp::Revised, r))
            }
            Ok(Wrote::Already(id)) => ToolDone::ok(format!("{KEPT_AS}{id}.")),
            Err(r) => ops_refused(r),
        }
    }

    /// Whether the text is about a sensitive category, which is saved only
    /// when the person's quote asks to remember it.
    async fn sensitive(&self, w: &WriteRequest) -> Result<bool, Refusal> {
        let Some(category) = self.recall.classifier().classify(&w.text).await else {
            return Ok(false);
        };
        if w.quote.as_deref().is_some_and(explicit_request) {
            return Ok(true);
        }
        let msg = format!(
            "This is about {}: it is saved only when the person asks you to remember it.",
            category.as_str()
        );
        Err(Refusal {
            code: rules::SENSITIVE,
            message: msg,
        })
    }
}

fn read_shared() -> ToolDone {
    let msg = "This session read memory it may not change, so it changes none.";
    ToolDone::error(rules::READ_SHARED, msg)
}
