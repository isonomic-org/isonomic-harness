// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The attention feed (AGT-23): what each session needs from the person,
//! as metadata only, with the latest item per session kept for a late
//! subscriber.

mod common_agents;

use common_agents::*;
use harness_core::*;
use harness_host::{attention_of, AttentionKind};
use harness_policy::DecisionInput;

fn at(event: Event) -> SessionEvent {
    SessionEvent {
        session: SessionId::from("ses_1"),
        seq: 1,
        at: 0,
        turn: None,
        step: None,
        event,
    }
}

fn ended(stop: TurnStop) -> SessionEvent {
    at(Event::TurnEnd(TurnEnd {
        stop,
        steps: 1,
        duration_ms: 0,
        usage: Usage::default(),
        reason: None,
        error: None,
        budget: None,
    }))
}

/// The first event of `kind` in a session's log.
fn first(b: &Bench, s: &SessionId, kind: &str) -> SessionEvent {
    let mut log = b.m.log(s).into_iter();
    log.find(|e| e.event.type_name() == kind).expect(kind)
}

/// A flagged session whose page read asks; its turn waits on the person.
fn asking_approval(b: &Bench) -> SessionId {
    let s = b.create();
    b.flag(&s);
    b.m.model
        .calls(&[("read_url", r#"{"url":"https://example.org/a"}"#)]);
    b.send(&s, "Read the other page.");
    s
}

// T-AGT-23-1
#[test]
fn attention_kinds_follow_the_log_event() {
    let b = bench(&[("a.md", "A.\n")], "");
    let s = asking_approval(&b);
    let request = first(&b, &s, "approval.request");
    let q = b.create();
    b.m.model
        .calls(&[("ask_user", r#"{"prompt":"Which one?"}"#)]);
    b.send(&q, "Ask me.");
    let question = first(&b, &q, "question");
    let decision = {
        let id = match &request.event {
            Event::ApprovalRequest(r) => r.approval.clone(),
            _ => unreachable!(),
        };
        b.m.model.hang(Vec::new());
        let t = b.m.user_action(&b.shell, &s, &id);
        let h = &b.m.host;
        let decided = h.decide_approval(&b.shell, &s, &id, DecisionInput::Deny, None, Some(t));
        b.m.block_on(decided).unwrap();
        b.m.run();
        first(&b, &s, "approval.decision")
    };
    let kinds = [
        attention_of(&ended(TurnStop::Done), false),
        attention_of(&ended(TurnStop::Failed), false),
        attention_of(&ended(TurnStop::Budget), false),
        attention_of(&request, false),
        attention_of(&question, false),
        attention_of(&decision, true),
        attention_of(&ended(TurnStop::Cancelled), false),
    ];
    let want = [
        Some(AttentionKind::Done),
        Some(AttentionKind::Failed),
        Some(AttentionKind::Limit),
        Some(AttentionKind::NeedsApproval),
        Some(AttentionKind::NeedsAnswer),
        Some(AttentionKind::Cleared),
        None,
    ];
    assert_eq!(kinds, want);
}

// T-AGT-23-2
#[test]
fn late_subscriber_gets_latest_item_per_session() {
    let b = bench(&[("a.md", "A.\n")], "");
    let s1 = b.create();
    b.m.model.text("Hello.");
    b.send(&s1, "Hi.");
    let s2 = b.create();
    b.m.model
        .calls(&[("ask_user", r#"{"prompt":"Which one?"}"#)]);
    b.send(&s2, "Ask me.");
    let s3 = asking_approval(&b);
    let id = match first(&b, &s3, "approval.request").event {
        Event::ApprovalRequest(r) => r.approval,
        _ => unreachable!(),
    };
    b.m.model.hang(Vec::new());
    let t = b.m.user_action(&b.shell, &s3, &id);
    let h = &b.m.host;
    let decided = h.decide_approval(&b.shell, &s3, &id, DecisionInput::Deny, None, Some(t));
    b.m.block_on(decided).unwrap();
    b.m.run();
    let mut feed = b.m.block_on(h.subscribe_attention(&b.app)).unwrap();
    let items: Vec<_> = feed
        .ready()
        .into_iter()
        .map(|i| (i.session, i.kind))
        .collect();
    let want = vec![(s1, AttentionKind::Done), (s2, AttentionKind::NeedsAnswer)];
    assert_eq!(items, want);
}

// T-AGT-23-3
#[test]
fn attention_items_hold_no_content() {
    let b = bench(&[("secret-plan.md", "Meet at noon.\n")], "");
    let s = b.create();
    b.m.block_on(b.m.host.rename_session(&b.app, &s, "Trip".into()))
        .unwrap();
    let h = &b.m.host;
    let mut feed = b.m.block_on(h.subscribe_attention(&b.app)).unwrap();
    b.m.model
        .calls(&[("read_file", r#"{"path":"Design/secret-plan.md"}"#)]);
    b.m.model.text("the code is 4711");
    b.send(&s, "What is the plan?");
    let items = feed.ready();
    let done = items
        .iter()
        .find(|i| i.kind == AttentionKind::Done)
        .expect("a done item");
    let shown = format!("{done:?}");
    assert!(
        shown.contains("Trip") && shown.contains(s.as_str()),
        "{shown}"
    );
    assert!(
        !shown.contains("secret-plan") && !shown.contains("4711"),
        "{shown}"
    );
}
