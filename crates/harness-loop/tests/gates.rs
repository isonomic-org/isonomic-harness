// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Gates: a typed confirmation for a kit call that cannot be undone and
//! that no grant allows without asking, and one approval over several
//! calls of a step for an app that draws it (`docs/components.md`).

mod common;
use common::*;
use harness_core::access::{Access, GrantAnswer, PreviewItem, Scope};
use harness_core::components::Components;
use harness_core::*;
use harness_loop::*;

fn tools() -> Vec<ToolSpec> {
    let mut trash = spec(
        "trash_file",
        ToolKind::Engine,
        &[Effect::ModifiesData],
        Concurrency::Serial,
    );
    trash.scope = Some(ScopeKind::Folder);
    let mut note = spec(
        "save_note",
        ToolKind::Engine,
        &[Effect::ModifiesData],
        Concurrency::Serial,
    );
    note.scope = Some(ScopeKind::Store);
    vec![
        note,
        spec(
            "fetch",
            ToolKind::Engine,
            &[Effect::IngestsUntrustedContent],
            Concurrency::Parallel,
        ),
        spec("now", ToolKind::Engine, &[], Concurrency::Parallel),
        spec(
            "send_email",
            ToolKind::Engine,
            &[Effect::ActsOutward],
            Concurrency::Serial,
        ),
        spec(
            "post",
            ToolKind::Client,
            &[Effect::ActsOutward],
            Concurrency::Parallel,
        ),
        trash,
    ]
}

fn driver(batch: bool) -> Driver {
    let set = Components {
        batch,
        ..Components::default()
    };
    let cfg = Config::new(preset("test"), None, tools()).with_components(Some(set));
    Driver::with_profile(cfg, Profile::Intel)
}

fn requests(d: &Driver) -> Vec<ApprovalRequest> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ApprovalRequest(a) => Some(a.clone()),
            _ => None,
        })
        .collect()
}

fn decisions(d: &Driver) -> Vec<ApprovalDecision> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ApprovalDecision(a) => Some(a.clone()),
            _ => None,
        })
        .collect()
}

fn results(d: &Driver) -> Vec<ToolResult> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

fn calls(d: &Driver) -> Vec<CallId> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolCall(c) => Some(c.call.clone()),
            _ => None,
        })
        .collect()
}

fn decide(d: &mut Driver, approval: &ApprovalId, decision: Decision) -> Vec<Output> {
    d.send(Input::Decision(ApprovalDecision {
        remember: None,
        approval: approval.clone(),
        decision,
        basis: Basis::User,
        by: Decider {
            scope: DeciderScope::Shell,
            app: None,
        },
        answer: None,
        reason: None,
    }))
}

fn access(reversible: bool) -> Access {
    Access {
        sensitive: false,
        scope: Scope {
            kind: ScopeKind::Folder,
            id: "fld_1".into(),
            label: "Notes".into(),
        },
        preview: vec![PreviewItem {
            label: "File".into(),
            value: "Notes/plan.md".into(),
        }],
        reversible,
        remember: Remember::Session,
        confined: false,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
    }
}

/// Resolve the step's kit call, as the host does.
fn resolve(d: &mut Driver, reversible: bool, grant: GrantAnswer) {
    resolve_as(d, access(reversible), grant);
}

fn resolve_as(d: &mut Driver, access: Access, grant: GrantAnswer) {
    let call = d
        .outs
        .iter()
        .rev()
        .find_map(|o| match o {
            Output::Resolve { call, .. } => Some(call.call.clone()),
            _ => None,
        })
        .expect("a call to resolve");
    d.send(Input::Resolved {
        call,
        result: Ok((access, grant)),
    });
}

#[test]
fn a_call_that_cannot_be_undone_and_no_grant_allows_asks_for_typed_confirmation() {
    let mut d = driver(false);
    d.user("Delete the plan.");
    d.call_tools(&[("trash_file", r#"{"path":"Notes/plan.md"}"#)]);
    resolve(&mut d, false, GrantAnswer::Ask);
    let r = requests(&d);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].confirm, Some(Confirm::Typed));
    assert_eq!(r[0].reversible, Some(false));
    assert!(r[0].calls.is_empty(), "one call is not a batch");
    decide(&mut d, &r[0].approval, Decision::Allow);
    assert_eq!(d.runs.len(), 1);
}

#[test]
fn a_click_is_enough_when_the_call_can_be_undone_or_a_grant_allows_it() {
    for (reversible, grant) in [(true, GrantAnswer::Ask), (false, GrantAnswer::Allow)] {
        let mut d = driver(false);
        d.user("Delete the plan.");
        d.call_tools(&[("trash_file", r#"{"path":"Notes/plan.md"}"#)]);
        resolve(&mut d, reversible, grant.clone());
        let r = requests(&d);
        if r.is_empty() {
            // Undoable and allowed by a grant: no approval at all.
            assert!(reversible && grant == GrantAnswer::Allow);
            continue;
        }
        assert_eq!(r[0].confirm, None, "{reversible} {grant:?}: a click");
        let line = serde_json::to_string(&Event::ApprovalRequest(r[0].clone())).unwrap();
        assert!(!line.contains("confirm"), "absent means click: {line}");
    }
}

#[test]
fn a_write_to_a_store_asks_once_outside_content_is_in() {
    let store = || {
        let mut a = access(true);
        a.scope.kind = ScopeKind::Store;
        a
    };
    let mut d = driver(false);
    d.user("Save a note.");
    d.call_tools(&[("save_note", "{}")]);
    resolve_as(&mut d, store(), GrantAnswer::Allow);
    assert!(requests(&d).is_empty(), "undoable and granted: it runs");
    let call = d.runs.last().expect("ran").0.call.clone();
    d.tool_ok(&call, "Saved.");
    d.call_tools(&[("fetch", "{}")]);
    let call = d.runs.last().expect("ran").0.call.clone();
    assert_eq!(d.runs.last().unwrap().0.tool, "fetch");
    d.tool_ok(&call, "A page.");
    d.call_tools(&[("save_note", "{}")]);
    resolve_as(&mut d, store(), GrantAnswer::Allow);
    let r = requests(&d);
    assert_eq!(r.len(), 1, "after outside content it asks");
    assert_eq!(r[0].reversible, Some(false));
}

#[test]
fn a_tool_with_no_access_is_never_typed() {
    let mut d = driver(false);
    d.user("Email Ana.");
    d.call_tools(&[("send_email", "{}")]);
    let r = requests(&d);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].confirm, None);
}

#[test]
fn without_the_app_drawing_batches_serial_calls_ask_one_at_a_time() {
    let mut d = driver(false);
    d.user("Email the team.");
    d.call_tools(&[("send_email", "{}"), ("send_email", "{}")]);
    let r = requests(&d);
    assert_eq!(r.len(), 1);
    assert!(r[0].calls.is_empty());
    decide(&mut d, &r[0].approval, Decision::Allow);
    let id = d.runs[0].0.call.clone();
    d.tool_ok(&id, "Sent.");
    assert_eq!(requests(&d).len(), 2, "the second call asks on its own");
}

#[test]
fn serial_calls_to_one_tool_ask_once_and_run_in_order_when_allowed() {
    let mut d = driver(true);
    d.user("Email the team.");
    d.call_tools(&[
        ("send_email", r#"{"to":"ana"}"#),
        ("send_email", r#"{"to":"ben"}"#),
        ("send_email", r#"{"to":"cy"}"#),
        ("now", "{}"),
    ]);
    let ids = calls(&d);
    let r = requests(&d);
    assert_eq!(r.len(), 1, "one approval for the three calls");
    assert_eq!(r[0].call.as_ref(), Some(&ids[0]));
    assert_eq!(r[0].calls, ids[..3].to_vec());
    assert_eq!(r[0].summary, "3 calls to send_email");
    assert_eq!(r[0].effects, vec![Effect::ActsOutward]);
    decide(&mut d, &r[0].approval, Decision::Allow);
    assert_eq!(decisions(&d).len(), 1);
    // They still run one after another.
    for (n, id) in ids[..3].iter().enumerate() {
        assert_eq!(d.runs.len(), n + 1);
        assert_eq!(&d.runs[n].0.call, id);
        d.tool_ok(id, "Sent.");
    }
    assert_eq!(requests(&d).len(), 1, "nothing else asked");
    assert_eq!(d.runs.len(), 4, "now ran too");
    let now = d.runs[3].0.call.clone();
    d.tool_ok(&now, "Noon.");
    d.reply("Sent all three.");
    d.check();
}

#[test]
fn a_denied_batch_ends_every_call_it_covers_with_one_decision() {
    let mut d = driver(true);
    d.user("Email the team.");
    d.call_tools(&[("send_email", "{}"), ("send_email", "{}")]);
    let r = requests(&d);
    assert_eq!(r[0].calls.len(), 2);
    decide(&mut d, &r[0].approval, Decision::Deny);
    assert_eq!(decisions(&d).len(), 1);
    let res = results(&d);
    assert_eq!(res.len(), 2);
    assert!(res.iter().all(|x| x.outcome == ToolOutcome::Denied));
    assert!(d.runs.is_empty());
    d.reply("I did not send them.");
    d.check();
}

#[test]
fn a_batch_nobody_answers_times_out_once() {
    let mut d = driver(true);
    d.user("Email the team.");
    d.call_tools(&[("send_email", "{}"), ("send_email", "{}")]);
    d.advance(61_000);
    d.send(Input::Tick);
    let dec = decisions(&d);
    assert_eq!(dec.len(), 1);
    assert_eq!(dec[0].basis, Basis::Timeout);
    assert_eq!(results(&d).len(), 2);
    d.reply("Nobody approved.");
    d.check();
}

#[test]
fn a_cancelled_batch_is_decided_once() {
    let mut d = driver(true);
    d.user("Email the team.");
    d.call_tools(&[("send_email", "{}"), ("send_email", "{}")]);
    d.send(Input::Cancel);
    let dec = decisions(&d);
    assert_eq!(dec.len(), 1, "{dec:?}");
    assert_eq!(dec[0].basis, Basis::Cancelled);
    assert_eq!(results(&d).len(), 2);
    d.check();
}

#[test]
fn a_parallel_batch_asks_once_and_runs_together() {
    let mut d = driver(true);
    d.user("Post three times.");
    d.call_tools(&[("post", "{}"), ("post", "{}"), ("post", "{}")]);
    let r = requests(&d);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].calls.len(), 3);
    decide(&mut d, &r[0].approval, Decision::Allow);
    assert_eq!(d.runs.len(), 3);
    for id in calls(&d) {
        d.tool_ok(&id, "Posted.");
    }
    d.reply("Posted.");
    d.check();
}

#[test]
fn a_batch_covers_only_the_calls_that_follow_to_the_same_tool() {
    let mut d = driver(true);
    d.user("Email, then post.");
    d.call_tools(&[
        ("send_email", "{}"),
        ("send_email", "{}"),
        ("post", "{}"),
        ("send_email", "{}"),
    ]);
    let ids = calls(&d);
    let r = requests(&d);
    assert_eq!(r[0].calls, ids[..2].to_vec());
    decide(&mut d, &r[0].approval, Decision::Allow);
    d.tool_ok(&ids[0], "Sent.");
    d.tool_ok(&ids[1], "Sent.");
    // post asks on its own, then the last email on its own.
    let r = requests(&d);
    assert_eq!(r.len(), 2);
    assert_eq!(r[1].call.as_ref(), Some(&ids[2]));
    assert!(r[1].calls.is_empty());
    decide(&mut d, &r[1].approval, Decision::Allow);
    d.tool_ok(&ids[2], "Posted.");
    let r = requests(&d);
    assert_eq!(r.len(), 3);
    assert_eq!(r[2].call.as_ref(), Some(&ids[3]));
    decide(&mut d, &r[2].approval, Decision::Deny);
    d.reply("Done, but for the last email.");
    d.check();
}

#[test]
fn kit_calls_are_never_batched() {
    let mut d = driver(true);
    d.user("Delete both.");
    d.call_tools(&[
        ("trash_file", r#"{"path":"a.md"}"#),
        ("trash_file", r#"{"path":"b.md"}"#),
    ]);
    resolve(&mut d, true, GrantAnswer::Ask);
    let r = requests(&d);
    assert_eq!(r.len(), 1);
    assert!(
        r[0].calls.is_empty(),
        "each kit call resolves and asks alone"
    );
}

#[test]
fn a_denial_that_closes_an_open_batch_decides_it_once() {
    let mut d = driver(true);
    d.user("Post them.");
    let posts = [
        ("post", "{}"),
        ("post", "{}"),
        ("now", "{}"),
        ("post", "{}"),
    ];
    d.call_tools(&posts);
    let r = requests(&d);
    assert_eq!(r.len(), 2, "a batch of two, then one alone");
    assert_eq!(r[0].calls.len(), 2);
    decide(&mut d, &r[1].approval, Decision::Deny);
    let dec = decisions(&d);
    let batch = dec.iter().filter(|x| x.approval == r[0].approval).count();
    assert_eq!(batch, 1, "{dec:?}");
    assert_eq!(dec.len(), 2);
    let res = results(&d);
    let denied = res.iter().filter(|x| x.outcome == ToolOutcome::Denied);
    assert_eq!(denied.count(), 3);
    let now = d.runs[0].0.call.clone();
    d.tool_ok(&now, "12:00");
    d.reply("I posted nothing.");
    d.check();
}
