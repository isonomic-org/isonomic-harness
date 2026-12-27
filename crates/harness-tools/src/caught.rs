// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A tool call that cannot unwind into the host: a panic inside
//! `Tool::call` becomes a `tool.panic` result and the session goes on.

use crate::{Tool, ToolCtx, ToolDone, ToolOutput};
use harness_core::future::BoxFuture;
use harness_core::kits::tool_errors;
use harness_core::Value;
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::pin::Pin;
use std::task::{Context, Poll};

/// The result of a call that panicked.
pub fn panicked(tool: &str) -> ToolDone {
    let text = format!("{tool} failed inside. Nothing more is known.");
    ToolDone::error(tool_errors::PANIC, &text)
}

/// Run `tool.call(input, cx)`, polling it inside `catch_unwind`. A panic,
/// when the call is made or at any poll, is the result of [`panicked`].
pub fn call_caught<'a>(
    tool: &'a dyn Tool,
    input: &'a Value,
    cx: &'a ToolCtx,
) -> BoxFuture<'a, ToolOutput> {
    let name = tool.spec().name;
    match catch_unwind(AssertUnwindSafe(|| tool.call(input, cx))) {
        Ok(inner) => Box::pin(Caught {
            inner: Some(inner),
            name,
        }),
        Err(_) => Box::pin(std::future::ready(ToolOutput::Done(panicked(&name)))),
    }
}

/// A future whose panics become a result.
struct Caught<'a> {
    inner: Option<BoxFuture<'a, ToolOutput>>,
    name: String,
}

impl Future for Caught<'_> {
    type Output = ToolOutput;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<ToolOutput> {
        let Some(inner) = self.inner.as_mut() else {
            return Poll::Ready(ToolOutput::Done(panicked(&self.name)));
        };
        match catch_unwind(AssertUnwindSafe(|| inner.as_mut().poll(cx))) {
            Ok(poll) => poll,
            Err(_) => {
                self.inner = None;
                Poll::Ready(ToolOutput::Done(panicked(&self.name)))
            }
        }
    }
}
