// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the permission tests share: a host with the files kit on folder
//! Design, and the readers of a session's log.

#![allow(dead_code)]

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::Standing;
use std::sync::Arc;

pub fn design() -> Scope {
    Scope {
        kind: ScopeKind::Folder,
        id: "f1".into(),
        label: "Design".into(),
    }
}

/// A host whose app `chat` reads Design freely and writes it asking
/// first when `ask_first`; the first-party caller and a new session.
pub fn files(ask_first: bool) -> (MemoryHost, Arc<MemoryFs>, Caller, SessionId) {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "one\ntwo\n");
    let m = MemoryHost::with_files(memory_config(), Some(fs.clone()));
    for (effect, ask_first) in [
        (Effect::ReadsPrivateData, false),
        (Effect::ModifiesData, ask_first),
    ] {
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope: design(),
            ask_first,
        });
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = create(&m, &a, "test");
    (m, fs, a, s)
}

pub fn create(m: &MemoryHost, a: &Caller, preset: &str) -> SessionId {
    let create = m
        .host
        .create_session(a, &PresetId::from(preset), CreateOptions::default());
    m.block_on(create).unwrap()
}

pub fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
    }
}

pub fn send(m: &MemoryHost, a: &Caller, s: &SessionId, t: &str) {
    m.block_on(m.host.send(a, s, say(t))).unwrap();
}

pub fn results(m: &MemoryHost, s: &SessionId) -> Vec<ToolResult> {
    let log = m.log(s).into_iter();
    log.filter_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    })
    .collect()
}

pub fn requests(m: &MemoryHost, s: &SessionId) -> Vec<ApprovalRequest> {
    let log = m.log(s).into_iter();
    log.filter_map(|e| match e.event {
        Event::ApprovalRequest(r) => Some(r),
        _ => None,
    })
    .collect()
}

pub fn decisions(m: &MemoryHost, s: &SessionId) -> Vec<ApprovalDecision> {
    let log = m.log(s).into_iter();
    log.filter_map(|e| match e.event {
        Event::ApprovalDecision(d) => Some(d),
        _ => None,
    })
    .collect()
}

pub fn text(r: &ToolResult) -> String {
    let texts = r.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("")
}

pub fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

/// The shell decides the last open approval with a fresh token.
pub fn decide(m: &MemoryHost, s: &SessionId, d: DecisionInput, how: Option<Remember>) {
    let shell = m.caller(&m.shell_token());
    let id = requests(m, s).pop().expect("an open approval").approval;
    let t = m.user_action(&shell, s, &id);
    let decide = m.host.decide_approval(&shell, s, &id, d, how, Some(t));
    m.block_on(decide).unwrap();
}
