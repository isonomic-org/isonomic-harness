// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The audit trail of permissions: one record per approval, kept answer
//! and refusal, with the event's seq and call, and details that never
//! copy what was in the call.

mod policy_bench;

use harness_core::access::DenyRule;
use harness_core::*;
use harness_host::*;
use harness_toolkit::shell::{ScriptedExec, Step};
use policy_bench::*;

const PLANTED: &str = "planted-7f3a";

fn activity(m: &MemoryHost) -> Vec<AuditRecord> {
    m.block_on(m.host.activity(&Caller::shell(), None)).unwrap()
}

/// The permission records, in order: `(kind, detail)`.
fn trail(m: &MemoryHost) -> Vec<(String, String)> {
    activity(m)
        .into_iter()
        .filter(|r| AUDIT_KINDS.contains(&r.kind.as_str()))
        .map(|r| (r.kind, r.detail))
        .collect()
}

fn pair(kind: &str, detail: &str) -> (String, String) {
    (kind.to_owned(), detail.to_owned())
}

// T-PRM-29-1
#[test]
fn every_permission_event_has_one_record_in_log_order() {
    let (m, fs, a, s) = files(true);
    let path = format!("Design/{PLANTED}.txt");
    let input = format!("{{\"path\":\"{path}\",\"text\":\"{PLANTED}\"}}");
    m.model.calls(&[("write_file", input.as_str())]);
    send(&m, &a, &s, "Write.");
    decide(&m, &s, DecisionInput::Allow, Some(Remember::Session));
    assert!(fs.get("f1", &format!("{PLANTED}.txt")).is_some());
    let rule = DenyRule::new("write_file", "Design/secret/*");
    m.grants.deny(&AppId::from("chat"), rule).unwrap();
    m.model.calls(&[(
        "write_file",
        "{\"path\":\"Design/secret/a.txt\",\"text\":\"y\"}",
    )]);
    send(&m, &a, &s, "Write the secret.");
    assert_eq!(
        trail(&m),
        vec![
            pair("approval.request", "write_file asked under grant"),
            pair("approval.decision", "allow by shell, user, kept session"),
            pair("grant.remember", "modifies_data on folder, session"),
            pair("policy.denied", "write_file by rule"),
        ]
    );
    // Each record carries its event's seq and call.
    let log = m.log(&s);
    let seq_of = |f: &dyn Fn(&Event) -> bool| log.iter().find(|e| f(&e.event)).unwrap().seq;
    let records = activity(&m);
    let get = |k: &str| records.iter().find(|r| r.kind == k).unwrap();
    let asked = requests(&m, &s).remove(0);
    let req = get("approval.request");
    assert_eq!(req.seq, seq_of(&|e| matches!(e, Event::ApprovalRequest(_))));
    assert_eq!(req.call, asked.call);
    let dec = get("approval.decision");
    assert_eq!(
        dec.seq,
        seq_of(&|e| matches!(e, Event::ApprovalDecision(_)))
    );
    assert_eq!(dec.call, asked.call);
    assert_eq!(get("grant.remember").seq, dec.seq);
    let denied = results(&m, &s).pop().unwrap();
    let rec = get("policy.denied");
    assert_eq!(rec.call.as_ref(), Some(&denied.call));
    let result_seq = log
        .iter()
        .find(|e| matches!(&e.event, Event::ToolResult(r) if r.call == denied.call))
        .unwrap()
        .seq;
    assert_eq!(rec.seq, result_seq);
    // Every request has exactly one decision.
    let count = |k: &str| records.iter().filter(|r| r.kind == k).count();
    assert_eq!(count("approval.request"), count("approval.decision"));
    for r in &records {
        assert!(!r.detail.contains(PLANTED), "{r:?}");
        assert!(!r.detail.contains("secret/"), "{r:?}");
    }
}

// T-PRM-29-1 (the shell rows), T-PRM-29-2
#[test]
fn refusals_of_commands_are_recorded_by_name_and_count_only() {
    let (m, exec, a, s) = shell(ScriptedExec::cell());
    run(&m, &a, &s, "rm -rf /");
    let output = format!("API_TOKEN={PLANTED}-0123456789\n");
    exec.on("cat .env", Step::Exit { code: 0, output });
    // A confined command runs without asking.
    run(&m, &a, &s, "cat .env");
    exec.on(
        "make",
        Step::Exit {
            code: 0,
            output: String::new(),
        },
    );
    exec.refuse_many(10);
    run(&m, &a, &s, "make");
    assert_eq!(
        trail(&m),
        vec![
            pair("shell.forbidden", "root_delete"),
            pair("secrets.withheld", "1 withheld"),
            pair("sandbox.refused", "10 refused"),
        ]
    );
    for r in activity(&m) {
        assert!(!r.detail.contains(PLANTED), "{r:?}");
        assert!(!r.detail.contains("rm "), "{r:?}");
        assert!(!r.detail.contains(".env"), "{r:?}");
    }
}

// T-PRM-29-2 (a person's reason)
#[test]
fn a_denial_is_recorded_without_its_reason() {
    let (m, _exec, a, s) = shell(ScriptedExec::host());
    run(&m, &a, &s, &format!("rm -r {PLANTED}"));
    let id = requests(&m, &s).pop().unwrap().approval;
    let t = m.user_action(&a, &s, &id);
    let reason = Some(format!("Not {PLANTED}"));
    let deny = m
        .host
        .decide_approval_with(&a, &s, &id, DecisionInput::Deny, None, reason, Some(t));
    m.block_on(deny).unwrap();
    assert_eq!(
        trail(&m),
        vec![
            pair("approval.request", "run_command asked under executes_code"),
            pair("approval.decision", "deny by app, user"),
        ]
    );
    for r in activity(&m) {
        assert!(!r.detail.contains(PLANTED), "{r:?}");
    }
}

// T-PRM-29-1 (grant.revoked)
#[test]
fn a_grant_revoked_before_the_call_ran_is_recorded() {
    let (m, _fs, a, s) = files(true);
    m.model
        .calls(&[("write_file", "{\"path\":\"Design/a.txt\",\"text\":\"x\"}")]);
    send(&m, &a, &s, "Write.");
    m.grants.revoke(&AppId::from("chat"), &design());
    decide(&m, &s, DecisionInput::Allow, None);
    let kinds: Vec<String> = trail(&m).into_iter().map(|(k, _)| k).collect();
    assert_eq!(
        kinds,
        ["approval.request", "approval.decision", "grant.revoked"]
    );
    assert_eq!(trail(&m)[2].1, "write_file");
}

#[test]
fn every_kind_is_listed_once() {
    let mut kinds = AUDIT_KINDS.to_vec();
    kinds.sort();
    kinds.dedup();
    assert_eq!(kinds.len(), AUDIT_KINDS.len());
}
