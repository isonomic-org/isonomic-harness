// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host the web and browser tests share: the web and browser
//! services, a linked folder, web access on for `chat`, and turns the
//! scripted model plays.

#![allow(dead_code)]

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::browser::contract::pages;
use harness_toolkit::browser::ScriptedSurface;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::web::{web_grants, FakeEgress, FakeSearch};
use harness_toolkit::Standing;
use std::sync::Arc;

pub struct Rig {
    pub m: MemoryHost,
    pub web: Arc<FakeEgress>,
    pub surface: Arc<ScriptedSurface>,
    pub app: Caller,
    pub shell: Caller,
    pub files: Arc<MemoryFs>,
}

pub fn preset(autonomy: &str) -> String {
    preset_with(autonomy, "")
}

/// The preset, with more TOML at its end.
pub fn preset_with(autonomy: &str, more: &str) -> String {
    format!(
        "id = \"web-{autonomy}\"\nversion = 1\nname = \"Web\"\nclass = \"interactive\"\n\
         [persona]\nprompt = \"You are a test assistant.\"\n\
         [model]\nid = \"test:scripted\"\nmax_output_tokens = 256\n\
         [tools]\nallow = [\"ask_user\"]\n\
         [kits]\nuse = [\"web\", \"browser\", \"files\"]\n\
         [limits]\ntokens = 20000\nsteps = 8\nwall_ms = 60000\n\
         [policy]\nautonomy = \"{autonomy}\"\n{more}"
    )
}

/// A host with the web and browser services (and search, when asked),
/// a linked folder, and web access on for `chat`.
pub fn rig(search: bool) -> Rig {
    rig_with(search, "", false)
}

/// The same, each preset ending with `more`; with `saves`, the fake web
/// saves into the linked folder, so `save_url` is registered.
pub fn rig_with(search: bool, more: &str, saves: bool) -> Rig {
    let web = Arc::new(FakeEgress::new());
    web.serve("https://example.org/tea", "Tea", "Tea is a drink.\n");
    web.serve("https://example.org/members", "Members", "For members.\n");
    web.disallow("https://example.org/members");
    let surface = Arc::new(ScriptedSurface::new());
    for (url, doc) in pages() {
        surface.serve(url, doc);
    }
    let hits = [("Tea", "https://example.org/tea", "Tea is a drink.")];
    let deps = WebDeps {
        egress: Some(web.clone()),
        search: search.then(|| Arc::new(FakeSearch::new(&hits)) as _),
        surface: Some(surface.clone()),
        deny: Vec::new(),
    };
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "private notes\n");
    if saves {
        web.with_files(fs.clone());
    }
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = harness_policy::Autonomy::Trusted;
    let m = MemoryHost::with_web(cfg, Some(fs.clone()), None, deps);
    for grant in web_grants("chat") {
        m.grants.issue(grant);
    }
    m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect: Effect::ReadsPrivateData,
        scope: Scope {
            kind: ScopeKind::Folder,
            id: "f1".into(),
            label: "Design".into(),
        },
        ask_first: false,
    });
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    for autonomy in ["strict", "supervised", "trusted"] {
        m.block_on(m.host.put_preset(&app, preset_with(autonomy, more)))
            .unwrap();
    }
    Rig {
        m,
        web,
        surface,
        app,
        shell,
        files: fs,
    }
}

impl Rig {
    pub fn create(&self, autonomy: &str) -> SessionId {
        let id = PresetId::from(format!("web-{autonomy}").as_str());
        let made = self
            .m
            .host
            .create_session(&self.app, &id, CreateOptions::default());
        self.m.block_on(made).unwrap()
    }

    /// One turn in which the model makes these calls.
    pub fn turn(&self, s: &SessionId, says: &str, calls: &[(&str, &str)]) {
        self.m.model.calls(calls);
        let input = Input {
            content: vec![Block::text(says)],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.m
            .block_on(self.m.host.send(&self.app, s, input))
            .unwrap();
    }

    pub fn offered(&self, s: &SessionId) -> Vec<String> {
        self.m.model.requests.lock().unwrap().clear();
        self.turn(s, "Hi", &[]);
        let reqs = self.m.model.requests.lock().unwrap();
        reqs[0].tools.iter().map(|t| t.name.clone()).collect()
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

    /// The person allows the session's newest request, remembering `how`.
    pub fn allow(&self, s: &SessionId, how: Option<Remember>) {
        self.decide(s, DecisionInput::Allow, how);
    }

    pub fn decide(&self, s: &SessionId, what: DecisionInput, how: Option<Remember>) {
        let id = self.asked(s).last().expect("a request").approval.clone();
        let t = self.m.user_action(&self.shell, s, &id);
        let host = &self.m.host;
        let decided = host.decide_approval(&self.shell, s, &id, what, how, Some(t));
        self.m.block_on(decided).unwrap();
    }
}

pub fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

pub fn text(r: &ToolResult) -> &str {
    match r.content.first() {
        Some(Block::Text { text }) => text,
        other => panic!("one text block, not {other:?}"),
    }
}

/// The ref on the line of a result that names `name`.
pub fn ref_in(r: &ToolResult, name: &str) -> String {
    let line = text(r).lines().find(|l| l.contains(name)).expect("shown");
    let from = line.find("[ref=").expect("a ref") + 5;
    line[from..].split(']').next().unwrap().to_owned()
}
