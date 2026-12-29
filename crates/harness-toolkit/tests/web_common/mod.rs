// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the web kit's tests share: the kit over the fakes, a call
//! context, and running one call through its access step.

#![allow(dead_code)]

use harness_core::*;
use harness_toolkit::files::contract::wait;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::web::{FakeEgress, FakeSearch, WebKit, WebOpen};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

pub struct World {
    pub web: Arc<FakeEgress>,
    pub search: Arc<FakeSearch>,
    pub files: Arc<MemoryFs>,
    pub kit: Arc<WebKit>,
    pub tools: Vec<Arc<dyn Tool>>,
}

/// The kit over a fake web, a fake search over `hits`, and a file
/// service in which `chat` has the writable folder `Reports`.
pub fn world(hits: &[(&str, &str, &str, Option<&str>)]) -> World {
    let web = Arc::new(FakeEgress::new());
    let search = Arc::new(FakeSearch::with_dates(hits));
    let files = Arc::new(MemoryFs::new());
    files.link("chat", "reports", "Reports", false);
    web.with_files(files.clone());
    let kit = WebKit::with_files(web.clone(), Some(search.clone()), Some(files.clone()), None);
    let tools = kit.tools();
    World {
        web,
        search,
        files,
        kit,
        tools,
    }
}

impl World {
    /// Tell the kit how session `s1` was opened.
    pub fn open(&self, open: WebOpen) {
        self.kit.opened(&SessionId::from("s1"), open);
    }

    /// Run a call through its access step and then the call.
    pub fn run(&self, name: &str, input: &Value, cx: &ToolCtx) -> ToolDone {
        let tool = self
            .tools
            .iter()
            .find(|t| t.spec().name == name)
            .unwrap_or_else(|| panic!("{name} is registered"));
        if let Some(access) = tool.access(input, cx) {
            if let Err(done) = wait(access) {
                return done;
            }
        }
        match wait(tool.call(input, cx)) {
            ToolOutput::Done(done) => done,
            ToolOutput::Ask(_) => panic!("web tools never ask"),
        }
    }

    /// `read_url` of `url` at `now` ms, with extra fields.
    pub fn read(&self, url: &str, extra: &[(&str, Value)], now: u64) -> ToolDone {
        let mut pairs = vec![("url", Value::from(url))];
        pairs.extend(extra.iter().cloned());
        self.run("read_url", &Value::object(pairs), &cx("c1", None, now))
    }
}

/// A call context of `chat` in session `s1`.
pub fn cx(call: &str, cap: Option<usize>, now: u64) -> ToolCtx {
    ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from(call),
        now,
        child: None,
        result_cap: cap,
        turn: None,
        asker: None,
        approved: false,
    }
}

/// A result's text.
pub fn text(done: &ToolDone) -> String {
    done.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// A result's error code.
pub fn code_of(done: &ToolDone) -> Option<&str> {
    done.error.as_ref().map(|e| e.code.as_str())
}

/// `n` bytes of 50-byte lines, line `i` (from 1) reading `line i`.
pub fn lines(n: usize) -> String {
    (1..=n / 50)
        .map(|i| format!("{:<49}\n", format!("line {i}")))
        .collect()
}
