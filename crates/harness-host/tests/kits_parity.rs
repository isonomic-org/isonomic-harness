// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A host given its kits through the deprecated `Deps` fields and one
//! given the same kits through `Deps.kits` do the same: equal logs, equal
//! model requests and equal purges, over the files, shell, web, browser
//! and skills kits.

#![allow(deprecated)]
use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_log::MemoryStore;
use harness_skills::{MemorySkills, Root, SkillsKit};
use harness_toolkit::browser::contract::{pages, HOME};
use harness_toolkit::browser::ScriptedSurface;
use harness_toolkit::files::{FileSystem, MemoryFs};
use harness_toolkit::shell::{ExecBackend, ScriptedExec, Step};
use harness_toolkit::web::{web_grants, FakeEgress, FakeSearch};
use harness_toolkit::{BrowserKit, FilesKit, MemoryGrants, ShellKit, Standing, WebKit};
use harness_tools::Kit;
use std::sync::Arc;

const PRESET: &str = "id = \"all\"\nversion = 1\nclass = \"interactive\"\n\
    [persona]\nprompt = \"You help.\"\n[model]\nid = \"test:scripted\"\n\
    [tools]\nallow = [\"now\", \"skill_view\", \"skill_search\"]\n\
    [kits]\nuse = [\"files\", \"shell\", \"web\", \"browser\"]\n\
    [skills]\nuse = [\"bundled\"]\n\
    [limits]\ntokens = 100000\nsteps = 16\nwall_ms = 600000\n\
    [policy]\nautonomy = \"trusted\"\n";

const NOTES: &str = "---\nname: notes\ndescription: How to take notes.\n---\nWrite them down.\n";

struct Rig {
    host: Host,
    store: Arc<MemoryStore>,
    model: Arc<ScriptedModel>,
    spawner: Arc<MemorySpawner>,
    fs: Arc<MemoryFs>,
    app: Caller,
}

fn design() -> Scope {
    Scope {
        kind: ScopeKind::Folder,
        id: "f1".into(),
        label: "Design".into(),
    }
}

/// The same services, given as the deprecated fields (`legacy`) or as kits.
fn rig(legacy: bool) -> Rig {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "one\ntwo\n");
    let exec = Arc::new(ScriptedExec::host());
    exec.on(
        "ls",
        Step::Exit {
            code: 0,
            output: "notes.md\n".into(),
        },
    );
    let web = Arc::new(FakeEgress::new());
    web.serve("https://example.org/tea", "Tea", "Tea is a drink.\n");
    let search = Arc::new(FakeSearch::new(&[(
        "Tea",
        "https://example.org/tea",
        "Tea is a drink.",
    )]));
    let surface = Arc::new(ScriptedSurface::new());
    for (url, doc) in pages() {
        surface.serve(url, doc);
    }
    let skills = Arc::new(MemorySkills::new());
    skills.put(Root::Bundled, None, "notes", NOTES);
    let grants = Arc::new(MemoryGrants::default());
    for (effect, ask_first) in [
        (Effect::ReadsPrivateData, false),
        (Effect::ModifiesData, false),
        (Effect::ExecutesCode, true),
    ] {
        grants.issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope: design(),
            ask_first,
        });
    }
    for grant in web_grants("chat") {
        grants.issue(grant);
    }

    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let store = Arc::new(MemoryStore::new());
    let model = Arc::new(ScriptedModel::default());
    let files = fs.clone() as Arc<dyn FileSystem>;
    let exec = exec as Arc<dyn ExecBackend>;
    let kits: Vec<Arc<dyn Kit>> = if legacy {
        Vec::new()
    } else {
        vec![
            FilesKit::new(files.clone()),
            WebKit::new(web.clone(), Some(search.clone())),
            Arc::new(BrowserKit::new(surface.clone())),
            ShellKit::new(exec.clone(), grants.clone()),
            SkillsKit::new(skills.clone()),
        ]
    };
    let deps = Deps {
        store: store.clone(),
        model: model.clone(),
        clients: Arc::new(MemoryClients::default()),
        scopes: Arc::new(MemoryScopes::default()),
        blobs: Arc::new(MemoryBlobs::default()),
        spawner: spawner.clone(),
        clock,
        executor: Arc::new(InProcessExecutor::new(spawner.clone())),
        locale: Arc::new(FixedLocale),
        presets: Arc::new(harness_host::MemoryPresets::default()),
        grants: Some(grants),
        kits,
        results: Arc::new(harness_tools::MemoryResults::new()),
        files: legacy.then_some(files),
        skills: legacy.then_some(skills as Arc<dyn harness_skills::SkillStore>),
        web: match legacy {
            true => WebDeps {
                egress: Some(web),
                search: Some(search),
                surface: Some(surface),
                deny: Vec::new(),
            },
            false => WebDeps::default(),
        },
        exec: legacy.then_some(exec),
        notifier: None,
        desktop: None,
    };
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = harness_policy::Autonomy::Trusted;
    Rig {
        host: Host::new(deps, cfg),
        store,
        model,
        spawner,
        fs,
        app: Caller::app("chat", AppKind::FirstParty),
    }
}

impl Rig {
    fn block_on<T>(&self, fut: impl std::future::Future<Output = T>) -> T {
        let out = self.spawner.block_on(fut);
        self.spawner.run();
        out
    }

    fn turn(&self, s: &SessionId, says: &str, calls: &[(&str, &str)]) {
        self.model.calls(calls);
        self.model.text("Done.");
        let input = Input {
            content: vec![Block::text(says)],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.block_on(self.host.send(&self.app, s, input)).unwrap();
    }
}

/// Everything one host did for the script, and what its purge answered.
fn run(legacy: bool) -> (Vec<SessionEvent>, Vec<Vec<String>>, String, (u64, u64)) {
    let r = rig(legacy);
    r.block_on(r.host.put_preset(&r.app, PRESET.to_owned()))
        .unwrap();
    let made = r
        .host
        .create_session(&r.app, &PresetId::from("all"), CreateOptions::default());
    let s = r.block_on(made).unwrap();
    let page = format!("{{\"url\":\"{HOME}\"}}");
    let says = format!("Read https://example.org/tea and my notes, and open {HOME}.");
    r.turn(
        &s,
        &says,
        &[
            ("page_open", &page),
            ("skill_view", "{\"name\":\"notes\"}"),
            ("read_url", "{\"url\":\"https://example.org/tea\"}"),
            ("web_search", "{\"query\":\"tea\"}"),
        ],
    );
    r.turn(
        &s,
        "Fix the notes.",
        &[
            ("read_file", "{\"path\":\"Design/notes.md\"}"),
            (
                "edit_file",
                "{\"path\":\"Design/notes.md\",\"find\":\"two\",\"replace\":\"2\"}",
            ),
        ],
    );
    // A command asks first; the person cancels the turn instead.
    r.turn(
        &s,
        "List the folder.",
        &[("run_command", "{\"path\":\"Design\",\"command\":\"ls\"}")],
    );
    r.block_on(r.host.cancel(&r.app, &s)).unwrap();
    let first = r.store.events(&s).into_iter().find_map(|e| e.turn).unwrap();
    let at = ForkPoint::AfterTurn(first);
    let fork = r.block_on(r.host.fork_session(&r.app, &s, at, ForkReason::Branch));
    let fork = fork.expect("the fork succeeds");
    let mut log = r.store.events(&s);
    log.extend(r.store.events(&fork));
    // Every model request's tool names, in order.
    let tools = r
        .model
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|q| q.tools.iter().map(|t| t.name.clone()).collect())
        .collect();
    let notes = r.fs.get("f1", "notes.md").unwrap_or_default();
    let shell = Caller::shell();
    let purged = r.block_on(r.host.purge(&shell, &AppId::from("chat")));
    let purged = purged.map(|p| (p.events, p.blobs)).unwrap_or((0, 0));
    (log, tools, notes, purged)
}

#[test]
fn the_deprecated_fields_and_the_kits_make_the_same_host() {
    let (log, tools, notes, purged) = run(false);
    // The script reached every kit.
    for name in [
        "read_file",
        "run_command",
        "read_url",
        "page_open",
        "skill_view",
    ] {
        assert!(tools[0].contains(&name.to_string()), "{name} is offered");
    }
    let ok = |tool: &str| {
        let call = log.iter().find_map(|e| match &e.event {
            Event::ToolCall(c) if c.tool == tool => Some(c.call.clone()),
            _ => None,
        });
        log.iter().any(|e| match &e.event {
            Event::ToolResult(r) => Some(&r.call) == call.as_ref() && r.outcome == ToolOutcome::Ok,
            _ => false,
        })
    };
    for tool in [
        "read_file",
        "read_url",
        "web_search",
        "page_open",
        "skill_view",
        "edit_file",
    ] {
        assert!(ok(tool), "{tool} ran");
    }
    assert!(log
        .iter()
        .any(|e| matches!(e.event, Event::ApprovalRequest(_))));
    assert_eq!(notes, "one\n2\n");
    assert!(purged.0 > 0);
    assert!(tools.len() > 1, "more than one model request");

    let legacy = run(true);
    assert_eq!(legacy.0, log, "equal logs");
    assert_eq!(legacy.1, tools, "equal offers");
    assert_eq!(legacy.2, notes);
    assert_eq!(legacy.3, purged);
}

#[test]
fn the_builder_takes_kits_model_profile_and_clock() {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    let model = Arc::new(ScriptedModel::default());
    let clock = Arc::new(ManualClock::new(1_800_000_000_000));
    let m = MemoryHost::builder()
        .kit(FilesKit::new(fs))
        .model(model.clone())
        .profile(Some(Profile::High))
        .clock(clock.clone())
        .build();
    assert!(Arc::ptr_eq(&m.model, &model));
    assert!(Arc::ptr_eq(&m.clock, &clock));
    m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect: Effect::ReadsPrivateData,
        scope: design(),
        ask_first: false,
    });
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let start = m.log(&s).into_iter().find_map(|e| match e.event {
        Event::SessionStart(st) => Some((e.at, st.profile)),
        _ => None,
    });
    assert_eq!(start, Some((1_800_000_000_000, Some(Profile::High))));
    m.model.text("Hi.");
    let hi = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, hi)).unwrap();
    let reqs = model.requests.lock().unwrap();
    assert!(reqs[0].tools.iter().any(|t| t.name == "read_file"));
}
