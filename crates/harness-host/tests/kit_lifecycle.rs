// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kits: the host tells them of each session in their order and lets go
//! in the reverse order; two kits of one name are refused; a kit that
//! cannot forget keeps the log; a tool that panics is a result.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_tools::contract::ProbeKit;
use harness_tools::{Tool, ToolCtx, ToolOutput};
use std::sync::{Arc, Mutex};

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn create(m: &MemoryHost, caller: &Caller) -> SessionId {
    let made = m
        .host
        .create_session(caller, &PresetId::from("test"), CreateOptions::default());
    m.block_on(made).unwrap()
}

// T-TLS-02-1
#[test]
fn kits_open_in_order_and_forget_in_reverse() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let (a, b, c) = (
        ProbeKit::sharing("a", log.clone()),
        ProbeKit::sharing("b", log.clone()),
        ProbeKit::sharing("c", log.clone()),
    );
    let m = MemoryHost::builder().kit(a.clone()).kit(b).kit(c).build();
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    create(&m, &app);
    let shell = m.caller(&m.shell_token());
    m.block_on(m.host.purge(&shell, &app.owner())).unwrap();
    let calls: Vec<String> = a
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("open:") || c.starts_with("forget:"))
        .collect();
    let want = [
        "open:a", "open:b", "open:c", "forget:c", "forget:b", "forget:a",
    ];
    assert_eq!(calls, want);
}

/// The tool names of the latest model request that offered tools.
fn offered(m: &MemoryHost) -> Vec<String> {
    let reqs = m.model.requests.lock().unwrap();
    let last = reqs.iter().rev().find(|r| !r.tools.is_empty());
    last.map(|r| r.tools.iter().map(|t| t.name.clone()).collect())
        .unwrap_or_default()
}

// T-TLS-02-3
#[test]
fn kit_revision_change_applies_at_turn_boundary() {
    let probe = ProbeKit::new("probe");
    let m = MemoryHost::builder().kit(probe.clone()).build();
    m.grants.issue(harness_toolkit::Standing {
        app: AppId::from("chat"),
        effect: Effect::ReadsPrivateData,
        scope: harness_core::access::Scope {
            kind: ScopeKind::Folder,
            id: "design".into(),
            label: "design".into(),
        },
        ask_first: false,
    });
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = create(&m, &app);
    m.block_on(m.host.send(&app, &s, say("Hi."))).unwrap();
    let has = |m: &MemoryHost| offered(m).iter().any(|n| n == "probe_a");
    assert!(!has(&m));
    // Tools that change without a new revision are not looked at.
    probe.offer("files", &["probe_a"]);
    m.block_on(m.host.send(&app, &s, say("Again."))).unwrap();
    assert!(!has(&m));
    probe.bump();
    m.block_on(m.host.send(&app, &s, say("And again.")))
        .unwrap();
    assert!(has(&m), "{:?}", offered(&m));
    probe.offer("files", &[]);
    probe.bump();
    m.block_on(m.host.send(&app, &s, say("Last."))).unwrap();
    assert!(!has(&m));
}

fn bare_deps(m: &MemoryHost) -> Deps {
    Deps::new(
        Arc::new(harness_log::MemoryStore::new()),
        m.model.clone(),
        m.clients.clone(),
        m.scopes.clone(),
        m.blobs.clone(),
        m.spawner.clone(),
        m.clock.clone(),
        Arc::new(InProcessExecutor::new(m.spawner.clone())),
        Arc::new(FixedLocale),
    )
}

#[test]
fn duplicate_kit_name_is_refused() {
    let m = MemoryHost::new();
    let mut deps = bare_deps(&m);
    deps.kits = vec![ProbeKit::new("files"), ProbeKit::new("files")];
    let got = Host::try_new(deps, memory_config()).err();
    assert_eq!(
        got,
        Some(HostError::InvalidInput("kit name taken: files".into()))
    );
}

/// A refused site whose host form is not certain stops the host: it is
/// never dropped, which would let the site through.
#[test]
#[allow(deprecated)]
fn an_uncertain_refused_site_is_refused() {
    let m = MemoryHost::new();
    let mut deps = bare_deps(&m);
    deps.web.deny = vec!["straße.example".into()];
    let got = Host::try_new(deps, memory_config()).err();
    let Some(HostError::InvalidInput(why)) = got else {
        panic!("{got:?}");
    };
    assert!(why.starts_with("[web] deny: \"straße.example\""), "{why}");
}

#[test]
fn failed_forget_keeps_that_log() {
    let probe = ProbeKit::new("probe");
    let m = MemoryHost::builder().kit(probe.clone()).build();
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = create(&m, &app);
    probe.fail_forget(&s);
    let shell = m.caller(&m.shell_token());
    assert!(m.block_on(m.host.purge(&shell, &app.owner())).is_err());
    assert!(!m.log(&s).is_empty(), "the log is kept");
}

/// A tool named `now` that panics when called.
struct Panics;
impl Tool for Panics {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "now".into(),
            description: "The time.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Engine,
            effects: Vec::new(),
            concurrency: Concurrency::Parallel,
            scope: None,
        }
    }
    fn call<'a>(&'a self, _: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        panic!("on purpose")
    }
}

#[test]
fn panicking_tool_is_recorded_as_tool_panic() {
    let mut cfg = memory_config();
    cfg.tools.retain(|t| t.spec().name != "now");
    cfg.tools.push(Arc::new(Panics));
    let m = MemoryHost::with(cfg);
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = create(&m, &app);
    m.model.calls(&[("now", "{}")]);
    m.block_on(m.host.send(&app, &s, say("What time is it?")))
        .unwrap();
    let result = m.log(&s).into_iter().find_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    let r = result.unwrap_or_else(|| {
        panic!(
            "{:#?}",
            m.log(&s)
                .iter()
                .map(|e| e.event.clone())
                .collect::<Vec<_>>()
        )
    });
    assert_eq!(r.error.unwrap().code, "tool.panic");
    assert_eq!(
        r.content,
        vec![Block::text("now failed inside. Nothing more is known.")]
    );
}
