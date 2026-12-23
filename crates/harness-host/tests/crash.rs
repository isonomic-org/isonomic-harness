// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A crash is the host dropped mid-turn; the restart is a new host over
//! the same store. The open turn is sealed when the session loads: a call
//! without a result gets a cancelled one, no tool runs again, and an
//! approval that was pending is gone.

use harness_core::access::Scope;
use harness_core::fault::FaultPlan;
use harness_core::*;
use harness_host::*;
use harness_toolkit::faults::FaultyFiles;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::{FilesKit, Standing};
use std::sync::Arc;

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
    }
}

fn create(m: &MemoryHost, c: &Caller) -> SessionId {
    let made = m
        .host
        .create_session(c, &PresetId::from("test"), CreateOptions::default());
    m.block_on(made).unwrap()
}

/// The host started again over `before`'s session store and presets.
fn restart(before: MemoryHost, kits: Vec<Arc<dyn harness_tools::Kit>>) -> MemoryHost {
    let (store, presets) = (before.store.clone(), before.presets.clone());
    drop(before);
    let mut b = MemoryHost::builder().restarted(store, presets);
    for k in kits {
        b = b.kit(k);
    }
    let after = b.build();
    assert_eq!(after.block_on(after.host.recover()), Ok(1));
    after
}

/// The calls of a session's log, and the results of each.
fn calls_and_results(m: &MemoryHost, s: &SessionId) -> (Vec<ToolCall>, Vec<ToolResult>) {
    let (mut calls, mut results) = (Vec::new(), Vec::new());
    for e in m.log(s) {
        match e.event {
            Event::ToolCall(c) => calls.push(c),
            Event::ToolResult(r) => results.push(r),
            _ => {}
        }
    }
    (calls, results)
}

fn last_stop(m: &MemoryHost, s: &SessionId) -> Option<TurnStop> {
    m.log(s).into_iter().rev().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t.stop),
        _ => None,
    })
}

/// The one result, cancelled by the restart, of the one call, says `said`.
fn interrupted(m: &MemoryHost, s: &SessionId, said: &str) {
    let (calls, results) = calls_and_results(m, s);
    assert_eq!(calls.len(), 1);
    assert_eq!(results.len(), 1, "one result for the open call");
    let r = &results[0];
    assert_eq!(r.call, calls[0].call);
    assert_eq!(r.outcome, ToolOutcome::Cancelled);
    let text = match r.content.first() {
        Some(Block::Text { text }) => text.as_str(),
        other => panic!("{other:?}"),
    };
    assert_eq!(text, said);
    assert_eq!(last_stop(m, s), Some(TurnStop::Interrupted));
}

#[test]
fn crash_between_call_and_result_does_not_rerun_the_tool() {
    let plan = Arc::new(FaultPlan::new());
    let inner = MemoryFs::new();
    inner.link("chat", "f1", "Design", false);
    let fs = Arc::new(FaultyFiles {
        inner,
        plan: plan.clone(),
    });
    // The write never ends: the host goes down while it runs.
    plan.hang("write");
    let kit = || -> Vec<Arc<dyn harness_tools::Kit>> { vec![FilesKit::new(fs.clone())] };
    let mut b = MemoryHost::builder();
    for k in kit() {
        b = b.kit(k);
    }
    let design = Scope {
        kind: ScopeKind::Folder,
        id: "f1".into(),
        label: "Design".into(),
    };
    for effect in [Effect::ReadsPrivateData, Effect::ModifiesData] {
        b.grants().issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope: design.clone(),
            ask_first: false,
        });
    }
    let m = b.build();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = create(&m, &a);
    m.model
        .calls(&[("write_file", "{\"path\":\"Design/a.md\",\"text\":\"a\"}")]);
    m.block_on(m.host.send(&a, &s, say("Write it."))).unwrap();
    let (calls, results) = calls_and_results(&m, &s);
    assert_eq!((calls.len(), results.len()), (1, 0), "the call is open");
    assert_eq!(plan.calls("write"), 1);
    assert_eq!(fs.inner.get("f1", "a.md"), None, "nothing was written");

    let m = restart(m, kit());
    // It had started: nobody knows how far it came.
    interrupted(&m, &s, runtime::OUTCOME_UNKNOWN);
    assert_eq!(plan.calls("write"), 1, "the tool did not run again");
    assert_eq!(fs.inner.get("f1", "a.md"), None);
    m.spawner.run();
    assert_eq!(plan.calls("write"), 1);
}

#[test]
fn pending_approval_is_expired_by_restart() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    let s = create(&m, &a);
    let post = ToolSpec {
        name: "post".into(),
        description: "Post a message.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![Effect::ActsOutward],
        concurrency: Concurrency::Serial,
        scope: None,
    };
    m.block_on(m.host.register_client_tools(&a, &s, vec![post]))
        .unwrap();
    m.model.calls(&[("post", "{}")]);
    m.block_on(m.host.send(&a, &s, say("Post it."))).unwrap();
    let pending = m.block_on(m.host.list_approvals(&shell)).unwrap();
    assert_eq!(pending.len(), 1, "the outward call waits for the person");
    let id = pending[0].request.approval.clone();
    let token = m.user_action(&shell, &s, &id);

    let m = restart(m, Vec::new());
    let shell = m.caller(&m.shell_token());
    // Loading the session closed the approval, so it is decided.
    let allow = m
        .host
        .decide_approval(&shell, &s, &id, DecisionInput::Allow, None, Some(token));
    assert_eq!(m.block_on(allow), Err(HostError::AlreadyDecided));
    assert!(m
        .block_on(m.host.list_approvals(&shell))
        .unwrap()
        .is_empty());
    interrupted(&m, &s, runtime::NOT_STARTED);
}
