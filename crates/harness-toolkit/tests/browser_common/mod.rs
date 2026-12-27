// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the browser kit's test files share: a scripted surface with its
//! tools, and running a call through its access step.

#![allow(dead_code)]

use harness_core::{AppId, Block, CallId, SessionId, Value};
use harness_toolkit::browser::{BrowserKit, ScriptedSurface};
use harness_toolkit::files::contract::wait;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// A scripted surface and the kit's tools over it.
pub struct World {
    pub surface: Arc<ScriptedSurface>,
    pub kit: BrowserKit,
    pub tools: Vec<Arc<dyn Tool>>,
}

pub fn world() -> World {
    let surface = Arc::new(ScriptedSurface::new());
    let kit = BrowserKit::new(surface.clone());
    let tools = kit.tools();
    World {
        surface,
        kit,
        tools,
    }
}

pub fn cx(call: &str) -> ToolCtx {
    ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from(call),
        now: 0,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
    }
}

pub fn args(pairs: &[(&str, &str)]) -> Value {
    Value::object(pairs.iter().map(|(k, v)| (*k, Value::from(*v))))
}

impl World {
    /// Resolve, then run, as the host runs an allowed call.
    pub fn run(&self, name: &str, input: &[(&str, &str)], call: &str) -> ToolDone {
        let tool = self.tools.iter().find(|t| t.spec().name == name).unwrap();
        let (input, cx) = (args(input), cx(call));
        if let Err(done) = wait(tool.access(&input, &cx).expect("a page tool resolves")) {
            return done;
        }
        match wait(tool.call(&input, &cx)) {
            ToolOutput::Done(done) => done,
            ToolOutput::Ask(_) => panic!("page tools never ask"),
        }
    }
}

pub fn text(d: &ToolDone) -> String {
    d.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

pub fn code_of(d: &ToolDone) -> Option<&str> {
    d.error.as_ref().map(|e| e.code.as_str())
}
