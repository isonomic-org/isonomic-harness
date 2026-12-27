// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The loop's guards: a session no one can be asked in refuses what
//! would ask, and the breaker tells the model to stop after three
//! denials in a row and asks nothing more after six.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;

fn send_tool() -> ToolSpec {
    spec(
        "send_email",
        ToolKind::Client,
        &[Effect::ActsOutward],
        Concurrency::Serial,
    )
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

fn asked(d: &Driver) -> usize {
    d.own()
        .iter()
        .filter(|e| matches!(e.event, Event::ApprovalRequest(_)))
        .count()
}

fn deny_last(d: &mut Driver) {
    let approval = d
        .last_of(|e| match e {
            Event::ApprovalRequest(a) => Some(a.approval.clone()),
            _ => None,
        })
        .unwrap();
    d.send(Input::Decision(ApprovalDecision {
        remember: None,
        approval,
        decision: Decision::Deny,
        basis: Basis::User,
        by: Decider {
            scope: DeciderScope::Shell,
            app: None,
        },
        answer: None,
        reason: None,
    }));
}

// T-PRM-26-2 (in the loop: the host creates interactive sessions only)
#[test]
fn a_session_no_one_can_be_asked_in_refuses_what_would_ask() {
    let mut p = preset("test");
    p.class = SessionClass::Autonomous;
    let mut d = Driver::with(Config::new(p, None, vec![send_tool()]));
    d.user("Send it.");
    // The turn ends once its steps are all refused; until then each call
    // is refused without asking.
    for i in 0..20 {
        d.call_tools(&[("send_email", &format!(r#"{{"to":"p{i}"}}"#))]);
    }
    let r = results(&d);
    assert!(r.len() >= 6, "{}", r.len());
    for r in &r {
        assert_eq!(r.outcome, ToolOutcome::Denied);
        let code = r.error.as_ref().map(|e| e.code.as_str());
        assert!(
            matches!(code, Some("policy.unattended" | "policy.breaker")),
            "{code:?}"
        );
    }
    assert_eq!(asked(&d), 0, "no approval is written");
    assert!(d.runs.is_empty());
}

#[test]
fn the_unattended_line_follows_the_date() {
    let line = harness_policy::unattended::CONTEXT_LINE;
    let mut p = preset("test");
    p.class = SessionClass::Autonomous;
    let mut cfg = Config::new(p, None, vec![]);
    cfg.outside_frame = true;
    let mut d = Driver::with(cfg);
    d.send(Input::User {
        content: vec![Block::text("Go.")],
        context: Some(ctx(None)),
        memory: None,
    });
    let text = d
        .last_of(|e| match e {
            Event::System(s) if s.origin == SystemOrigin::Context => Some(s.text.clone()),
            _ => None,
        })
        .unwrap();
    let (date, rest) = text.split_once(").").unwrap();
    assert!(date.starts_with("Current date: "));
    assert!(rest.starts_with(&format!(" {line}")), "{text}");
}

// T-PRM-27-1, T-PRM-27-2 are in `harness_policy::breaker`; this is the
// loop's part of them.
#[test]
fn three_denials_tell_the_model_to_stop_and_six_ask_no_more() {
    let mut d = Driver::with(Config::new(preset("test"), None, vec![send_tool()]));
    d.user("Send them.");
    for i in 0..6 {
        d.call_tools(&[("send_email", &format!(r#"{{"to":"p{i}"}}"#))]);
        deny_last(&mut d);
    }
    let r = results(&d);
    let stop = harness_policy::breaker::STOP_TEXT;
    let text = |r: &ToolResult| match r.content.first() {
        Some(Block::Text { text }) => text.clone(),
        _ => String::new(),
    };
    assert!(!text(&r[1]).contains(stop));
    assert!(
        text(&r[2]).ends_with(&format!("\n\n{stop}")),
        "{}",
        text(&r[2])
    );
    assert!(!text(&r[3]).contains(stop));
    assert_eq!(asked(&d), 6);
    d.call_tools(&[("send_email", r#"{"to":"q"}"#)]);
    let last = results(&d).pop().unwrap();
    assert_eq!(last.error.unwrap().code, "policy.breaker");
    assert_eq!(asked(&d), 6, "the seventh is not asked");
}
