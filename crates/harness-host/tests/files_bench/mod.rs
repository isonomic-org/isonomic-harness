// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the host's files tests share: a host with the files kit over a
//! memory store (with a document reader), the web kit for an outward
//! call, and presets at each autonomy level.

#![allow(dead_code)]

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::files::{FakeReader, FilesKit, MemoryFs};
use harness_toolkit::web::{web_grants, FakeEgress, FakeSearch};
use harness_toolkit::{Standing, WebKit};
use std::sync::Arc;

pub struct Bench {
    pub m: MemoryHost,
    pub fs: Arc<MemoryFs>,
    pub reader: Arc<FakeReader>,
    pub app: Caller,
    pub shell: Caller,
}

pub fn design() -> Scope {
    Scope {
        kind: ScopeKind::Folder,
        id: "f1".into(),
        label: "Design".into(),
    }
}

fn preset(autonomy: &str) -> String {
    format!(
        "id = \"files-{autonomy}\"\nversion = 1\nname = \"Files\"\nclass = \"interactive\"\n\
         [persona]\nprompt = \"You are a test assistant.\"\n\
         [model]\nid = \"test:scripted\"\nmax_output_tokens = 256\n\
         [tools]\nallow = [\"ask_user\", \"notify\"]\n\
         [kits]\nuse = [\"files\", \"web\", \"media\", \"documents\"]\n\
         [limits]\ntokens = 200000\nsteps = 8\nwall_ms = 60000\n\
         [policy]\nautonomy = \"{autonomy}\"\n"
    )
}

/// Design linked for `chat` with `seed`, and the store `restart` gives
/// when the host is started again over another's.
pub fn bench_over(
    seed: &[(&str, &str)],
    restart: Option<(Arc<harness_log::store::MemoryStore>, Arc<MemoryPresets>)>,
) -> Bench {
    bench_with(seed, restart, |b, _| b)
}

/// [`bench_over`] with more set on the host's builder.
pub fn bench_with(
    seed: &[(&str, &str)],
    restart: Option<(Arc<harness_log::store::MemoryStore>, Arc<MemoryPresets>)>,
    more: impl FnOnce(MemoryHostBuilder, &Arc<MemoryFs>) -> MemoryHostBuilder,
) -> Bench {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    for (path, text) in seed {
        fs.put("f1", path, text);
    }
    let reader = Arc::new(FakeReader::new(&["pdf"]));
    let egress = Arc::new(FakeEgress::new());
    let hits = [("Tea", "https://example.org/tea", "Tea is a drink.")];
    let search = Arc::new(FakeSearch::new(&hits));
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = harness_policy::Autonomy::Trusted;
    let mut b = MemoryHost::builder().config(cfg);
    let again = restart.is_some();
    if let Some((store, presets)) = restart {
        b = b.restarted(store, presets);
    }
    let m = b
        .kit(FilesKit::with_reader(fs.clone(), reader.clone()))
        .kit(WebKit::new(egress, Some(search)));
    let m = more(m, &fs).build();
    for grant in web_grants("chat") {
        m.grants.issue(grant);
    }
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    // Started again, the host has the presets already.
    for autonomy in ["strict", "supervised", "trusted"]
        .iter()
        .filter(|_| !again)
    {
        m.block_on(m.host.put_preset(&app, preset(autonomy)))
            .unwrap();
    }
    Bench {
        m,
        fs,
        reader,
        app,
        shell,
    }
}

pub fn bench(seed: &[(&str, &str)]) -> Bench {
    bench_over(seed, None)
}

pub fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

impl Bench {
    /// A standing grant on Design for `chat`.
    pub fn grant(&self, effect: Effect) {
        self.m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope: design(),
            ask_first: false,
        });
    }

    pub fn create(&self, autonomy: &str) -> SessionId {
        let id = PresetId::from(format!("files-{autonomy}").as_str());
        let made = self
            .m
            .host
            .create_session(&self.app, &id, CreateOptions::default());
        self.m.block_on(made).unwrap()
    }

    /// One turn in which the model makes these calls.
    pub fn turn(&self, s: &SessionId, says: &str, calls: &[(&str, &str)]) {
        self.send(s, say(says), calls);
    }

    pub fn send(&self, s: &SessionId, input: Input, calls: &[(&str, &str)]) {
        if !calls.is_empty() {
            self.m.model.calls(calls);
        }
        self.m
            .block_on(self.m.host.send(&self.app, s, input))
            .unwrap();
    }

    /// The tools offered in the newest request that offered any.
    pub fn offered(&self) -> Vec<String> {
        let reqs = self.m.model.requests.lock().unwrap();
        let last = reqs.iter().rev().find(|r| !r.tools.is_empty());
        last.map(|r| r.tools.iter().map(|t| t.name.clone()).collect())
            .unwrap_or_default()
    }

    pub fn results(&self, s: &SessionId) -> Vec<ToolResult> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    pub fn asked(&self, s: &SessionId) -> Vec<ApprovalRequest> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalRequest(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    /// The person decides the session's newest request.
    pub fn decide(&self, s: &SessionId, allow: bool) {
        let id = self.asked(s).last().expect("a request").approval.clone();
        let t = self.m.user_action(&self.shell, s, &id);
        let what = match allow {
            true => DecisionInput::Allow,
            false => DecisionInput::Deny,
        };
        let host = &self.m.host;
        let decided = host.decide_approval(&self.shell, s, &id, what, None, Some(t));
        self.m.block_on(decided).unwrap();
    }
}

/// The text of a result.
pub fn text(r: &ToolResult) -> String {
    r.content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.as_str(),
            _ => "",
        })
        .collect()
}

/// The code of a failed result.
pub fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}
