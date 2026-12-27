// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `result_read`: read a kept result a part at a time, or its lines that
//! hold some text.

use super::{find_lines, read_part, KeptError, ResultStore, READ_CAP};
use crate::{Tool, ToolCtx, ToolDone, ToolOutput};
use harness_core::future::BoxFuture;
use harness_core::kits::runtime::{runtime_spec, RESULT_READ};
use harness_core::kits::tool_errors as code;
use harness_core::*;
use std::sync::Arc;

/// The `result_read` tool over a store.
pub struct ResultRead {
    store: Arc<dyn ResultStore>,
}

impl ResultRead {
    /// The tool over `store`.
    pub fn new(store: Arc<dyn ResultStore>) -> Arc<Self> {
        Arc::new(Self { store })
    }
}

fn answer(done: ToolDone) -> ToolOutput {
    ToolOutput::Done(done)
}

impl Tool for ResultRead {
    fn spec(&self) -> ToolSpec {
        runtime_spec(RESULT_READ)
            .map(|s| s.tool_spec())
            .unwrap_or_else(|| unreachable!())
    }

    fn timeout_ms(&self, _: &Value, _: &ToolCtx) -> Option<u64> {
        Some(crate::deadline::READ_MS)
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(id) = input
                .get("call")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                return answer(ToolDone::error(
                    code::INPUT,
                    "result_read needs the field `call`.",
                ));
            };
            let call = CallId::new(id);
            let part = match input.get("part") {
                Some(Value::Number(Number::Unsigned(n))) => *n as usize,
                Some(Value::Number(Number::Float(f))) if f.fract() == 0.0 && *f >= 0.0 => {
                    *f as usize
                }
                Some(Value::Number(_)) => 0,
                _ => 1,
            };
            let text = match self.store.read(&cx.session, &call).await {
                Ok(t) => t,
                Err(KeptError::Unknown) => {
                    let msg = format!("No kept result has the call id {id}.");
                    return answer(ToolDone::error(code::RESULT_UNKNOWN, &msg));
                }
                Err(KeptError::Gone) => {
                    let msg = "That result is no longer kept. Run the call again if you need it.";
                    return answer(ToolDone::error(code::RESULT_GONE, msg));
                }
                Err(KeptError::Failed(m)) => {
                    return answer(ToolDone::error(code::RESULT_UNKNOWN, &m))
                }
            };
            let cap = cx.result_cap.unwrap_or(READ_CAP);
            let find = input
                .get("find")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let got = match find {
                Some(f) => find_lines(&text, f, cap, part).map(|t| match t.is_empty() {
                    true => format!("No line of call {id} contains \"{f}\"."),
                    false => t,
                }),
                None => read_part(&call, &text, cap, part),
            };
            match got {
                Ok(t) => answer(ToolDone::ok(t)),
                Err(n) => {
                    let msg = format!("call {id} has {n} parts.");
                    answer(ToolDone::error(code::INPUT, &msg))
                }
            }
        })
    }
}
