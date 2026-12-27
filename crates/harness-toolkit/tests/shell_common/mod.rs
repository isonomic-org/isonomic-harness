// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell tools' tests share: a kit over the scripted backend
//! with one folder linked for commands, and small readers of a result.

#![allow(dead_code, clippy::result_large_err)]

use harness_core::access::{Access, Scope};
use harness_core::*;
use harness_toolkit::shell::contract::wait;
use harness_toolkit::shell::{ScriptedExec, ShellKit, ShellTool, Step};
use harness_toolkit::{MemoryGrants, Standing};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

pub fn folder(id: &str, label: &str) -> Scope {
    Scope {
        kind: ScopeKind::Folder,
        id: id.into(),
        label: label.into(),
    }
}

pub fn grant(effect: Effect, scope: Scope) -> Standing {
    Standing {
        app: AppId::from("chat"),
        effect,
        scope,
        ask_first: false,
    }
}

pub struct Kit {
    pub exec: Arc<ScriptedExec>,
    pub grants: Arc<MemoryGrants>,
    pub tools: Vec<Arc<ShellTool>>,
}

/// Design is linked for reading, writing and commands; Archive for
/// reading only.
pub fn kit_over(exec: ScriptedExec) -> Kit {
    let design = folder("f1", "Design");
    let grants = Arc::new(MemoryGrants::new(vec![
        grant(Effect::ReadsPrivateData, design.clone()),
        grant(Effect::ModifiesData, design.clone()),
        grant(Effect::ExecutesCode, design),
        grant(Effect::ReadsPrivateData, folder("f2", "Archive")),
    ]));
    let exec = Arc::new(exec);
    let tools = ShellKit::new(exec.clone(), grants.clone()).shell_tools();
    Kit {
        exec,
        grants,
        tools,
    }
}

pub fn kit() -> Kit {
    kit_over(ScriptedExec::host())
}

pub fn cx(session: &str, call: u32) -> ToolCtx {
    ToolCtx {
        session: SessionId::from(session),
        app: AppId::from("chat"),
        call: CallId::from(format!("cal_{call:04}").as_str()),
        now: 0,
        child: None,
        result_cap: Some(2048),
        turn: None,
        asker: None,
        approved: false,
    }
}

pub fn args<const N: usize>(pairs: [(&str, &str); N]) -> Value {
    Value::object(pairs.map(|(k, v)| (k, Value::from(v))))
}

pub fn run_in(line: &str) -> Value {
    args([("path", "Design"), ("command", line)])
}

impl Kit {
    pub fn tool(&self, name: &str) -> &Arc<ShellTool> {
        self.tools.iter().find(|t| t.spec().name == name).unwrap()
    }

    pub fn access(&self, name: &str, input: &Value, cx: &ToolCtx) -> Result<Access, ToolDone> {
        wait(
            self.tool(name)
                .access(input, cx)
                .expect("a kit tool resolves"),
        )
    }

    pub fn call(&self, name: &str, input: &Value, cx: &ToolCtx) -> ToolDone {
        match wait(self.tool(name).call(input, cx)) {
            ToolOutput::Done(d) => d,
            ToolOutput::Ask(_) => panic!("shell tools never ask a question"),
        }
    }

    /// Resolve and run, as the host does for an allowed call.
    pub fn go(&self, name: &str, input: &Value, cx: &ToolCtx) -> ToolDone {
        match self.access(name, input, cx) {
            Ok(_) => self.call(name, input, cx),
            Err(done) => done,
        }
    }

    pub fn run(&self, n: u32, line: &str) -> ToolDone {
        self.go("run_command", &run_in(line), &cx("s1", n))
    }
}

pub fn text(done: &ToolDone) -> &str {
    match done.content.first() {
        Some(Block::Text { text }) => text,
        _ => "",
    }
}

pub fn code(done: &ToolDone) -> Option<&str> {
    done.error.as_ref().map(|e| e.code.as_str())
}

pub fn meta<'a>(done: &'a ToolDone, key: &str) -> Option<&'a Value> {
    done.meta.as_ref().and_then(|m| m.get(key))
}

pub fn stays() -> Step {
    Step::Stay {
        first: "listening\n".into(),
        later: vec!["GET /\n".into(), "GET /about\n".into()],
        exit: None,
    }
}

/// A small seeded source of numbers for the random cases.
pub struct Rng(pub u64);

impl Rng {
    /// A number below `below`.
    pub fn next(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % below
    }
}
