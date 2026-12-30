// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The offer in the host (`docs/tools.md`): what the model is shown, what
//! stays findable, and what neither, by the kits, grants, count and bytes.

use harness_core::access::Scope;
use harness_core::future::BoxFuture;
use harness_core::offer::KitMember;
use harness_core::*;
use harness_host::*;
use harness_toolkit::Standing;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

/// A files-kit tool that counts its runs.
struct Counted {
    name: &'static str,
    effect: Effect,
    runs: Arc<AtomicUsize>,
}

impl Tool for Counted {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.into(),
            description: "Work in a linked folder.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Engine,
            effects: vec![self.effect.clone()],
            concurrency: Concurrency::Serial,
            scope: Some(ScopeKind::Folder),
        }
    }
    fn call<'a>(&'a self, _: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        self.runs.fetch_add(1, SeqCst);
        Box::pin(async { ToolOutput::Done(ToolDone::ok("done")) })
    }
    fn kit(&self) -> Option<KitMember> {
        Some(KitMember {
            kit: "files",
            core: self.name == "read_a",
        })
    }
}

const READS: [&str; 6] = ["read_a", "read_b", "read_c", "read_d", "read_e", "read_f"];
const WRITES: [&str; 2] = ["write_a", "write_b"];

fn host(runs: &Arc<AtomicUsize>) -> MemoryHost {
    host_of(runs, &READS)
}

fn host_of(runs: &Arc<AtomicUsize>, reads: &[&'static str]) -> MemoryHost {
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    for (names, effect) in [
        (reads, Effect::ReadsPrivateData),
        (&WRITES[..], Effect::ModifiesData),
    ] {
        for name in names {
            tools.push(Arc::new(Counted {
                name,
                effect: effect.clone(),
                runs: runs.clone(),
            }));
        }
    }
    let m = MemoryHost::builder()
        .profile(Some(Profile::Intel))
        .tools(tools)
        .build();
    m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect: Effect::ReadsPrivateData,
        scope: Scope {
            kind: ScopeKind::Folder,
            id: "design".into(),
            label: "design".into(),
        },
        ask_first: false,
    });
    m
}

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn session(m: &MemoryHost) -> (Caller, SessionId) {
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    (a, s)
}

fn offered(m: &MemoryHost) -> Vec<String> {
    let reqs = m.model.requests.lock().unwrap();
    reqs[0].tools.iter().map(|t| t.name.clone()).collect()
}

// T-TLS-04-3
#[test]
fn tool_without_grant_is_not_offered_or_found() {
    let runs = Arc::new(AtomicUsize::new(0));
    let m = host(&runs);
    let (a, s) = session(&m);
    m.model.calls(&[("write_a", "{}")]);
    m.block_on(m.host.send(&a, &s, say("Write it."))).unwrap();
    let names = offered(&m);
    let reads = names.iter().filter(|n| n.starts_with("read_")).count();
    assert_eq!(reads, 4, "the intel count: {names:?}");
    assert!(!names.iter().any(|n| n.starts_with("write_")), "{names:?}");
    assert_eq!(runs.load(SeqCst), 0, "a tool without a grant never runs");
    let result = m.log(&s).into_iter().find_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    let result = result.expect("the call has a result");
    assert_ne!(result.outcome, ToolOutcome::Ok);
}

fn grant_writes(m: &MemoryHost) {
    m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect: Effect::ModifiesData,
        scope: Scope {
            kind: ScopeKind::Folder,
            id: "design".into(),
            label: "design".into(),
        },
        ask_first: false,
    });
}

fn first_tools(m: &MemoryHost, s: &SessionId) -> Vec<String> {
    let start = m.log(s).into_iter().find_map(|e| match e.event {
        Event::StepStart(st) => st.tools,
        _ => None,
    });
    start
        .expect("a tool list")
        .iter()
        .map(|t| t.name.clone())
        .collect()
}

fn system_text(m: &MemoryHost, s: &SessionId) -> String {
    let mut texts = m.log(s).into_iter().filter_map(|e| match e.event {
        Event::System(x) if x.origin == SystemOrigin::Preset => Some(x.text),
        _ => None,
    });
    texts.next_back().expect("a system text")
}

// T-TLS-17-4
#[test]
fn find_tool_is_offered_only_when_something_was_left_out() {
    let runs = Arc::new(AtomicUsize::new(0));
    let m = host_of(&runs, &READS[..3]);
    let (a, s) = session(&m);
    m.model.text("Fine.");
    m.block_on(m.host.send(&a, &s, say("Hi."))).unwrap();
    let tools = first_tools(&m, &s);
    assert!(!tools.contains(&"find_tool".to_string()), "{tools:?}");
    assert!(!system_text(&m, &s).contains("find_tool"));

    let m = host_of(&runs, &READS[..3]);
    grant_writes(&m);
    let (a, s) = session(&m);
    m.model.text("Fine.");
    m.block_on(m.host.send(&a, &s, say("Hi."))).unwrap();
    let tools = first_tools(&m, &s);
    assert!(tools.contains(&"find_tool".to_string()), "{tools:?}");
    assert!(system_text(&m, &s).contains("More tools through find_tool: "));
}

// T-TLS-17-3
#[test]
fn found_tools_are_inside_kits_capability_and_grants() {
    let runs = Arc::new(AtomicUsize::new(0));
    let m = host(&runs);
    let (a, s) = session(&m);
    let names: Vec<&str> = READS.iter().chain(WRITES.iter()).copied().collect();
    let calls: Vec<(String, String)> = names
        .iter()
        .map(|n| ("find_tool".to_string(), format!("{{\"query\":\"{n}\"}}")))
        .collect();
    let calls: Vec<(&str, &str)> = calls
        .iter()
        .map(|(t, i)| (t.as_str(), i.as_str()))
        .collect();
    m.model.calls(&calls);
    m.block_on(m.host.send(&a, &s, say("Find."))).unwrap();
    for e in m.log(&s) {
        if let Event::ToolResult(r) = e.event {
            let text = format!("{:?}", r.content);
            assert!(
                !text.contains("write_"),
                "a tool with no grant is never found: {text}"
            );
        }
    }
    assert_eq!(runs.load(SeqCst), 0);
}

fn client(name: &str, description: &str) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: description.into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![Effect::ReadsPrivateData],
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

fn clients() -> Vec<ToolSpec> {
    let long = "Look up a record in the app, by its name, its tag or its date. ".repeat(10);
    (0..6)
        .map(|i| client(&format!("app_lookup_{i}"), &long))
        .collect()
}

// T-TLS-16-3
#[test]
fn client_tools_over_budget_are_found_not_offered() {
    let runs = Arc::new(AtomicUsize::new(0));
    let m = host_of(&runs, &READS[..3]);
    let (a, s) = session(&m);
    m.block_on(m.host.register_client_tools(&a, &s, clients()))
        .unwrap();
    m.model.text("Fine.");
    m.block_on(m.host.send(&a, &s, say("Hi."))).unwrap();
    let tools = first_tools(&m, &s);
    let shown = tools
        .iter()
        .filter(|t| t.starts_with("app_lookup_"))
        .count();
    assert!(shown < 6, "{tools:?}");
    assert!(tools.contains(&"find_tool".to_string()), "{tools:?}");
    let reqs = m.model.requests.lock().unwrap();
    let bytes: usize = reqs[0]
        .tools
        .iter()
        .map(harness_core::offer::bytes::spec_bytes)
        .sum();
    assert!(bytes <= 2_048, "{bytes}");
}

// T-TLS-19-3
#[test]
fn client_description_never_enters_system_text() {
    let runs = Arc::new(AtomicUsize::new(0));
    let m = host_of(&runs, &READS[..3]);
    let (a, s) = session(&m);
    m.block_on(m.host.register_client_tools(&a, &s, clients()))
        .unwrap();
    m.model.text("Fine.");
    m.block_on(m.host.send(&a, &s, say("Hi."))).unwrap();
    let text = system_text(&m, &s);
    assert!(text.contains("app_lookup_"), "{text}");
    assert!(!text.contains("Look up a record"), "{text}");
}
