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
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    for (names, effect) in [
        (&READS[..], Effect::ReadsPrivateData),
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
