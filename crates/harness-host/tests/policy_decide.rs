// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deciding approvals through the host: the person's reason, timeouts,
//! what a session answer covers, and tokens past their lifetime.

mod policy_bench;

use harness_core::*;
use harness_host::*;
use harness_toolkit::shell::{ScriptedExec, Step};
use policy_bench::*;

// T-PRM-06-2
#[test]
fn a_hidden_character_in_a_command_is_refused_before_asking() {
    let (m, exec, a, s) = shell(ScriptedExec::host());
    run(&m, &a, &s, "echo hello wo\\u202erld");
    let r = results(&m, &s);
    assert_eq!(code(&r[0]), Some("tool.input"));
    assert!(
        text(&r[0]).contains("U+202E at character 14"),
        "{}",
        text(&r[0])
    );
    assert!(requests(&m, &s).is_empty());
    assert!(exec.ran().is_empty());
}

// T-PRM-06-3
#[test]
fn a_card_too_large_to_read_is_never_shown() {
    let (m, fs, a, s) = files(true);
    let input = format!(
        "{{\"path\":\"Design/big.txt\",\"text\":\"{}\"}}",
        "x".repeat(70_000)
    );
    m.model.calls(&[("write_file", input.as_str())]);
    send(&m, &a, &s, "Write.");
    let r = results(&m, &s);
    assert_eq!(code(&r[0]), Some("approval.too_large"));
    assert_eq!(
        text(&r[0]),
        "This is too large to show for approval. Do it in smaller parts."
    );
    assert!(requests(&m, &s).is_empty());
    assert_eq!(fs.get("f1", "big.txt"), None);
}

// T-PRM-07-2
#[test]
fn denial_reason_reaches_the_model() {
    let (m, exec, a, s) = shell(ScriptedExec::host());
    exec.on(
        "rm -r build",
        Step::Exit {
            code: 0,
            output: String::new(),
        },
    );
    run(&m, &a, &s, "rm -r build");
    let id = requests(&m, &s)[0].approval.clone();
    let t = m.user_action(&a, &s, &id);
    let reason = Some("Use trash_path instead".to_owned());
    let deny = m
        .host
        .decide_approval_with(&a, &s, &id, DecisionInput::Deny, None, reason, Some(t));
    m.block_on(deny).unwrap();
    let r = results(&m, &s);
    assert_eq!(r[0].outcome, ToolOutcome::Denied);
    assert_eq!(
        text(&r[0]),
        "The person denied this action: Use trash_path instead"
    );
    let d = decisions(&m, &s);
    assert_eq!(d[0].reason.as_deref(), Some("Use trash_path instead"));
    assert!(exec.ran().is_empty());
}

#[test]
fn a_reason_over_the_limit_is_refused_and_the_approval_stays() {
    let (m, _exec, a, s) = shell(ScriptedExec::host());
    run(&m, &a, &s, "ls");
    let id = requests(&m, &s)[0].approval.clone();
    let t = m.user_action(&a, &s, &id);
    let long = Some("x".repeat(16_385));
    let deny = m
        .host
        .decide_approval_with(&a, &s, &id, DecisionInput::Deny, None, long, Some(t));
    let err = m.block_on(deny).unwrap_err();
    assert!(
        matches!(&err, HostError::InvalidInput(w) if w == "reason"),
        "{err:?}"
    );
    let pending = m.block_on(m.host.list_approvals(&a)).unwrap();
    assert_eq!(pending.len(), 1);
}

// T-PRM-08-2
#[test]
fn timeout_is_a_denial_by_the_host() {
    let (m, _exec, a, s) = shell(ScriptedExec::host());
    run(&m, &a, &s, "ls");
    assert_eq!(requests(&m, &s).len(), 1);
    m.advance(600_000);
    m.run();
    let d = decisions(&m, &s);
    assert_eq!(d.len(), 1);
    assert_eq!(
        (d[0].decision.clone(), d[0].basis.clone()),
        (Decision::Deny, Basis::Timeout)
    );
    assert_eq!(d[0].by.scope, DeciderScope::Host);
    let r = results(&m, &s);
    assert_eq!(
        text(&r[0]),
        "No one approved this in time, so it was not done."
    );
}

// T-PRM-09-2
#[test]
fn session_answer_does_not_cover_another_tool() {
    let (m, _fs, a, s) = files(true);
    m.model
        .calls(&[("write_file", "{\"path\":\"Design/a.txt\",\"text\":\"x\"}")]);
    send(&m, &a, &s, "Write.");
    decide(&m, &s, DecisionInput::Allow, Some(Remember::Session));
    let edit = "{\"path\":\"Design/notes.md\",\"find\":\"two\",\"replace\":\"2\"}";
    m.model.calls(&[("edit_file", edit)]);
    send(&m, &a, &s, "Edit.");
    let asked = requests(&m, &s);
    assert_eq!(asked.len(), 2);
    let call = asked[1].call.clone().unwrap();
    let tool = m.log(&s).into_iter().find_map(|e| match e.event {
        Event::ToolCall(c) if c.call == call => Some(c.tool),
        _ => None,
    });
    assert_eq!(tool.as_deref(), Some("edit_file"));
}

// T-PRM-10-3
#[test]
fn expired_token_does_not_decide() {
    let (m, _exec, a, s) = shell(ScriptedExec::host());
    run(&m, &a, &s, "ls");
    let id = requests(&m, &s)[0].approval.clone();
    let t = m.user_action(&a, &s, &id);
    m.clock.advance(121_000);
    let allow = m
        .host
        .decide_approval(&a, &s, &id, DecisionInput::Allow, None, Some(t));
    assert_eq!(m.block_on(allow), Err(HostError::MissingUserAction));
    let pending = m.block_on(m.host.list_approvals(&a)).unwrap();
    assert_eq!(pending.len(), 1, "still pending");
}

#[test]
fn a_token_for_another_card_does_not_decide() {
    let (m, _exec, a, s) = shell(ScriptedExec::host());
    run(&m, &a, &s, "ls");
    let id = requests(&m, &s)[0].approval.clone();
    let other = user_actions::Target::Shown {
        approval: id.clone(),
        digest: "0000000000000000".into(),
    };
    let t = m.action_token(&a, &s, other);
    let allow = m
        .host
        .decide_approval(&a, &s, &id, DecisionInput::Allow, None, Some(t));
    assert_eq!(m.block_on(allow), Err(HostError::MissingUserAction));
}
