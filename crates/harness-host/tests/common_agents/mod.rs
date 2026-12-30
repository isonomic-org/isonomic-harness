// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the host's helper tests share: a host with the files kit over a
//! linked folder `Design`, the web kit over a scripted web, a preset that
//! uses the `agents` kit, and a lane of the scripted model for helpers.

#![allow(dead_code)]

use harness_core::access::Scope;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::web::FakeEgress;
use harness_toolkit::{FilesKit, Standing, WebKit};
use harness_tools::{Kit, Tool};
use std::sync::{Arc, Mutex};

/// The lane of helpers' requests.
pub const CHILD: &str = "child";

pub mod suite;

#[allow(unused_imports)]
pub use suite::{call, said};

/// A kit that keeps what it hears.
#[derive(Default)]
pub struct Ears(pub Mutex<Vec<(SessionId, Vec<Block>)>>);

impl Kit for Ears {
    fn name(&self) -> &'static str {
        "ears"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        Vec::new()
    }

    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        harness_core::future::ready(Ok(()))
    }

    fn heard(&self, session: &SessionId, content: &[Block]) {
        let mut heard = self.0.lock().unwrap();
        heard.push((session.clone(), content.to_vec()));
    }
}

impl Ears {
    /// What a session was heard to say.
    pub fn of(&self, s: &SessionId) -> Vec<Vec<Block>> {
        let heard = self.0.lock().unwrap();
        heard
            .iter()
            .filter(|(id, _)| id == s)
            .map(|(_, b)| b.clone())
            .collect()
    }
}

pub struct Bench {
    pub m: MemoryHost,
    pub ears: Arc<Ears>,
    pub fs: Arc<MemoryFs>,
    pub web: Arc<FakeEgress>,
    pub app: Caller,
    pub shell: Caller,
}

/// The preset `agents`: the files, web and agents kits, and the
/// `[delegate]` lines given.
pub fn preset_as(id: &str, autonomy: &str, delegate: &str) -> String {
    format!(
        "id = \"{id}\"\nversion = 1\nname = \"Agents\"\nclass = \"interactive\"\n\
         [persona]\nprompt = \"You are a test assistant.\"\n\
         [model]\nid = \"test:scripted\"\nmax_output_tokens = 256\n\
         [tools]\nallow = [\"todo\", \"ask_user\"]\n\
         [kits]\nuse = [\"files\", \"web\", \"agents\"]\n\
         [limits]\ntokens = 200000\nsteps = 16\nwall_ms = 600000\n\
         [policy]\nautonomy = \"{autonomy}\"\n\
         [delegate]\n{delegate}\n"
    )
}

fn preset(autonomy: &str, delegate: &str) -> String {
    let id = match autonomy {
        "strict" => "agents-strict",
        _ => "agents",
    };
    preset_as(id, autonomy, delegate)
}

/// A host over `store` (a fresh one when `None`) with Design holding
/// `seed`, read without asking, and the preset `agents`.
pub fn bench_on(seed: &[(&str, &str)], delegate: &str, restart: Option<&MemoryHost>) -> Bench {
    configured(seed, delegate, restart, MemoryHost::builder())
}

pub fn configured(
    seed: &[(&str, &str)],
    delegate: &str,
    restart: Option<&MemoryHost>,
    builder: MemoryHostBuilder,
) -> Bench {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    for (path, text) in seed {
        fs.put("f1", path, text);
    }
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = harness_policy::Autonomy::Trusted;
    let mut b = builder.config(cfg);
    if let Some(old) = restart {
        b = b.restarted(old.store.clone(), old.presets.clone());
    }
    let web = Arc::new(FakeEgress::new());
    web.serve("https://example.org/", "Example", "An example page.");
    web.serve("https://example.org/a", "A", "Page a.");
    let ears = Arc::new(Ears::default());
    let m = b
        .kit(ears.clone())
        .kit(FilesKit::new(fs.clone()))
        .kit(WebKit::new(web.clone(), None))
        .build();
    m.model.lane(harness_host::Lane {
        name: CHILD,
        pick: |r| r.system.starts_with("You are a helper"),
    });
    let scope = |kind, id: &str, label: &str| Scope {
        kind,
        id: id.into(),
        label: label.into(),
    };
    let grants = [
        (
            Effect::ReadsPrivateData,
            scope(ScopeKind::Folder, "f1", "Design"),
        ),
        (
            Effect::ModifiesData,
            scope(ScopeKind::Folder, "f1", "Design"),
        ),
        (
            Effect::IngestsUntrustedContent,
            scope(ScopeKind::Web, "*", "The web"),
        ),
        (Effect::ActsOutward, scope(ScopeKind::Site, "*", "Any site")),
    ];
    for (effect, scope) in grants {
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope,
            ask_first: false,
        });
    }
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    for autonomy in ["supervised", "strict"]
        .iter()
        .filter(|_| restart.is_none())
    {
        let p = preset(autonomy, delegate);
        m.block_on(m.host.put_preset(&app, p)).unwrap();
    }
    Bench {
        m,
        ears,
        fs,
        web,
        app,
        shell,
    }
}

pub fn bench(seed: &[(&str, &str)], delegate: &str) -> Bench {
    bench_on(seed, delegate, None)
}

pub fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
    }
}

impl Bench {
    pub fn create(&self) -> SessionId {
        self.create_on("agents")
    }

    pub fn create_on(&self, preset: &str) -> SessionId {
        let id = PresetId::from(preset);
        // Titled, so no title request takes a scripted reply.
        let opts = CreateOptions {
            title: Some("Test".into()),
            ..CreateOptions::default()
        };
        let made = self.m.host.create_session(&self.app, &id, opts);
        self.m.block_on(made).unwrap()
    }

    pub fn send(&self, s: &SessionId, text: &str) {
        self.m
            .block_on(self.m.host.send(&self.app, s, say(text)))
            .unwrap();
        self.m.run();
    }

    /// A helper's next request answered with one call.
    pub fn child_call(&self, tool: &str, input: &str) {
        self.m
            .model
            .push_on(CHILD, Reply::Events(call(tool, input)));
    }

    /// A helper's next request is held open.
    pub fn child_hangs(&self) {
        self.m.model.push_on(CHILD, Reply::Hang(Vec::new()));
    }

    /// Both flags set in `s`: a page read, then a file read.
    pub fn flag(&self, s: &SessionId) {
        let file = r#"{"path":"Design/a.md"}"#;
        let page = r#"{"url":"https://example.org/"}"#;
        self.m.model.calls(&[("read_url", page)]);
        self.m.model.calls(&[("read_file", file)]);
        self.m.model.text("Read both.");
        self.send(s, "Read the example page and a.md.");
    }

    /// The helper sessions in the store.
    pub fn children(&self) -> Vec<SessionId> {
        let filter = SessionFilter {
            class: Some(SessionClass::Delegated),
            ..SessionFilter::default()
        };
        let page = self
            .m
            .block_on(self.m.host.list_sessions(&self.shell, filter));
        page.unwrap().items.into_iter().map(|s| s.id).collect()
    }

    /// The tool results of a session's log.
    pub fn results(&self, s: &SessionId) -> Vec<ToolResult> {
        let found = self.m.log(s).into_iter().filter_map(|e| match e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        });
        found.collect()
    }

    /// How many events of this type a session's log holds.
    pub fn count(&self, s: &SessionId, kind: &str) -> usize {
        let log = self.m.log(s);
        log.iter().filter(|e| e.event.type_name() == kind).count()
    }
}

/// The text of a result.
pub fn text(r: &ToolResult) -> String {
    let parts = r.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    parts.collect()
}

/// A meta field of a result, as text.
pub fn meta(r: &ToolResult, key: &str) -> Option<String> {
    let v = r.meta.as_ref()?.get(key)?;
    Some(v.as_str().map_or_else(|| format!("{v:?}"), str::to_owned))
}
