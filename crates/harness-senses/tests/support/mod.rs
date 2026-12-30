// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A computer kit over a scripted desktop, run as the loop runs it:
//! `access`, then `call` after an allow.

#![allow(dead_code, clippy::result_large_err)]

use harness_core::access::Access;
use harness_core::*;
use harness_senses::screen::contract::wait;
use harness_senses::screen::fake::{ScriptedDesktop, Win};
use harness_senses::screen::{AppRef, ComputerKit, ComputerSettings};
use harness_tools::{Kit, MemoryResults, Tool, ToolCtx, ToolDone, ToolOutput};
use std::cell::Cell;
use std::sync::Arc;

pub const NOTES: &str = "org.example.notes";
pub const MAIL: &str = "org.example.mail";
pub use harness_core::kits::computer::READ_FROM_SCREEN as FIRST;

pub fn app(id: &str, name: &str) -> AppRef {
    AppRef {
        id: id.into(),
        name: name.into(),
    }
}

/// Notes in front with its `Shopping` window, and Mail behind.
pub fn scene() -> ScriptedDesktop {
    let shopping = [
        "window \"Shopping\"",
        "  button \"New\"",
        "  textbox \"Title\" = \"Milk\" (focused)",
        "  text \"2 items\"",
    ];
    ScriptedDesktop::new()
        .window(Win::new(app(NOTES, "Notes"), "Shopping", &shopping))
        .window(Win::new(
            app(MAIL, "Mail"),
            "Inbox",
            &["button \"Send\"", "row \"Hello\""],
        ))
}

pub struct Bed {
    pub desk: Arc<ScriptedDesktop>,
    pub kit: Arc<ComputerKit>,
    pub results: Arc<MemoryResults>,
    pub session: SessionId,
    calls: Cell<u32>,
    pub cap: Cell<Option<usize>>,
}

pub fn bed(desk: ScriptedDesktop) -> Bed {
    bed_with(desk, ComputerSettings::default())
}

pub fn bed_with(desk: ScriptedDesktop, settings: ComputerSettings) -> Bed {
    let desk = Arc::new(desk);
    let results = Arc::new(MemoryResults::default());
    let kit = ComputerKit::new(desk.clone(), results.clone(), settings);
    Bed {
        desk,
        kit,
        results,
        session: SessionId::new("ses_1"),
        calls: Cell::new(0),
        cap: Cell::new(Some(8_192)),
    }
}

impl Bed {
    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.kit.tools(
            &AppId::new("chat"),
            &self.session,
            &SessionClass::Interactive,
        )
    }

    pub fn names(&self) -> Vec<String> {
        self.tools().iter().map(|t| t.spec().name).collect()
    }

    fn tool(&self, name: &str) -> Arc<dyn Tool> {
        self.tools()
            .into_iter()
            .find(|t| t.spec().name == name)
            .expect("offered")
    }

    pub fn cx(&self, approved: bool) -> ToolCtx {
        ToolCtx {
            session: self.session.clone(),
            app: AppId::new("chat"),
            call: CallId::new(format!("call_{}", self.calls.get())),
            now: self.desk.now_ms(),
            child: None,
            result_cap: self.cap.get(),
            turn: None,
            asker: None,
            approved,
        }
    }

    /// `access` alone, under a new call id.
    pub fn ask(&self, name: &str, input: Value) -> Result<Access, ToolDone> {
        self.calls.set(self.calls.get() + 1);
        let tool = self.tool(name);
        wait(tool.access(&input, &self.cx(false)).expect("resolves"))
    }

    /// `call` of the last asked call, allowed or not.
    pub fn call(&self, name: &str, input: Value, approved: bool) -> ToolDone {
        let tool = self.tool(name);
        match wait(tool.call(&input, &self.cx(approved))) {
            ToolOutput::Done(d) => d,
            ToolOutput::Ask(_) => panic!("no question"),
        }
    }

    /// `access`, then `call` as after an allow.
    pub fn run(&self, name: &str, input: Value) -> ToolDone {
        match self.ask(name, input.clone()) {
            Err(done) => done,
            Ok(_) => self.call(name, input, true),
        }
    }
}

pub fn input(pairs: &[(&str, Value)]) -> Value {
    Value::object(pairs.iter().map(|(k, v)| (*k, v.clone())))
}

pub fn s(v: &str) -> Value {
    Value::from(v)
}

/// The result's first text block.
pub fn text(d: &ToolDone) -> String {
    d.content
        .iter()
        .find_map(|b| match b {
            Block::Text { text } => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The text without the untrusted first line.
pub fn body(text: &str) -> String {
    text.strip_prefix(FIRST)
        .map_or(text, |t| t.trim_start_matches('\n'))
        .to_owned()
}

pub fn code(d: &ToolDone) -> Option<&str> {
    d.error.as_ref().map(|e| e.code.as_str())
}

pub fn meta<'a>(d: &'a ToolDone, key: &str) -> Option<&'a Value> {
    d.meta.as_ref()?.get(key)
}
