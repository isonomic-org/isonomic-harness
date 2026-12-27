// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A call's own deadline: it counts running time only, and a tool that
//! ignores the stop is answered with its timeout once the grace is over.

mod gated;
use gated::*;
use harness_core::*;
use harness_host::*;
use std::sync::atomic::Ordering::SeqCst;

// T-TLS-11-3
#[test]
fn tool_that_ignores_stop_times_out_at_deadline_plus_grace() {
    let (m, go, a, s) = rig(vec![Effect::ReadsPrivateData]);
    m.model.calls(&[("now", "{}")]);
    m.model.text("It did not answer.");
    let sent = m.host.send(&a, &s, say("What time is it?"));
    let _ = m.block_on(sent);
    m.advance(29_000);
    assert!(
        results(&m, &s).is_empty(),
        "not due yet: {:?}",
        results(&m, &s)
    );
    m.advance(3_000);
    let r = results(&m, &s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Timeout);
    assert_eq!(
        r[0].error.as_ref().map(|e| e.code.as_str()),
        Some("tool.timeout")
    );
    assert_eq!(
        r[0].content,
        vec![Block::text(
            "now did not finish in 30 s and was stopped. Nothing was changed."
        )]
    );
    go.store(true, SeqCst);
    m.advance(1_000);
    assert_eq!(results(&m, &s).len(), 1, "a later answer is not recorded");
}

// T-TLS-11-2
#[test]
fn deadline_counts_running_time_only() {
    let (m, go, a, s) = rig(vec![Effect::ActsOutward]);
    m.model.calls(&[("now", "{}")]);
    m.model.text("Done.");
    let _ = m.block_on(m.host.send(&a, &s, say("Go.")));
    let asked = m.log(&s).into_iter().find_map(|e| match e.event {
        Event::ApprovalRequest(r) => Some(r.approval),
        _ => None,
    });
    let Some(id) = asked else {
        panic!("the call asks first");
    };
    // Longer than the deadline, within the approval's own time.
    m.advance(50_000);
    let shell = m.caller(&m.shell_token());
    let t = m.user_action(&shell, &s, &id);
    let decided = m
        .host
        .decide_approval(&shell, &s, &id, DecisionInput::Allow, None, Some(t));
    m.block_on(decided).unwrap();
    m.advance(10_000);
    go.store(true, SeqCst);
    m.advance(100);
    let r = results(&m, &s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Ok);
}
