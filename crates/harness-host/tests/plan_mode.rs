// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plan mode through the host (AGT-17): the owner turns it on, a changing
//! call is refused with nothing asked, and the review answers `plan`.

use harness_core::*;
use harness_host::*;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::{FilesKit, Standing};
use std::sync::Arc;

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn planning(m: &MemoryHost, a: &Caller) -> SessionId {
    let made = m
        .host
        .create_session(a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    m.block_on(m.host.set_mode(a, &s, Mode::Plan)).unwrap();
    s
}

fn results(m: &MemoryHost, s: &SessionId) -> Vec<ToolResult> {
    let found = m.log(s).into_iter().filter_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    found.collect()
}

fn count(m: &MemoryHost, s: &SessionId, kind: &str) -> usize {
    m.log(s)
        .iter()
        .filter(|e| e.event.type_name() == kind)
        .count()
}

fn review(m: &MemoryHost, a: &Caller, s: &SessionId, answer: AnswerInput) {
    let open = m.block_on(m.host.open_session(a, s)).unwrap().questions;
    assert_eq!(open.len(), 1, "the review is open");
    let t = Some(m.answer_action(a, s, &open[0]));
    m.block_on(m.host.answer_question(a, s, &open[0], answer, t))
        .unwrap();
}

// T-AGT-17-4
#[test]
fn plan_mode_denial_writes_no_approval_request() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = planning(&m, &a);
    m.model
        .calls(&[("write_file", r#"{"path":"Design/a.txt","text":"x"}"#)]);
    m.model.text("I will plan first.");
    m.block_on(m.host.send(&a, &s, say("Write a.txt.")))
        .unwrap();
    let r = results(&m, &s).pop().expect("a result");
    let code = r.error.map(|e| e.code);
    assert!(
        matches!(code.as_deref(), Some("plan.read_only" | "tool.unknown")),
        "{code:?}"
    );
    assert_eq!(count(&m, &s, "approval.request"), 0);
}

// T-AGT-17-3
#[test]
fn keep_planning_returns_the_persons_words() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = planning(&m, &a);
    m.model
        .calls(&[("plan", r#"{"steps":["Read","Edit a.txt"]}"#)]);
    m.block_on(m.host.send(&a, &s, say("Plan it."))).unwrap();
    m.model.text("I will change the plan.");
    let keep = AnswerInput {
        selected: Vec::new(),
        text: Some("Do not touch b.txt".into()),
        skipped: false,
    };
    review(&m, &a, &s, keep);
    let plan = results(&m, &s).pop().unwrap();
    assert_eq!(
        plan.content,
        vec![Block::text("The person wants changes: Do not touch b.txt")]
    );
    let modes = m.log(&s).into_iter().filter_map(|e| match e.event {
        Event::SessionStatus(st) => st.mode,
        _ => None,
    });
    let modes: Vec<Mode> = modes.collect();
    assert_eq!(modes, [Mode::Plan], "plan mode is still on");
}

// T-AGT-17-2
#[test]
fn approved_plan_turns_plan_mode_off_from_the_next_step() {
    // Design is linked and may be changed without asking, so the write
    // after the review runs under the normal policy.
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    let m = MemoryHost::builder().kit(FilesKit::new(fs.clone())).build();
    m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect: Effect::ModifiesData,
        scope: access::Scope {
            kind: ScopeKind::Folder,
            id: "f1".into(),
            label: "Design".into(),
        },
        ask_first: false,
    });
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = planning(&m, &a);
    m.model
        .calls(&[("plan", r#"{"steps":["Read","Edit a.txt"]}"#)]);
    m.block_on(m.host.send(&a, &s, say("Plan it."))).unwrap();
    m.model
        .calls(&[("write_file", r#"{"path":"Design/a.txt","text":"x"}"#)]);
    m.model.text("Carried it out.");
    let approve = AnswerInput {
        selected: vec!["1".into()],
        text: None,
        skipped: false,
    };
    review(&m, &a, &s, approve);
    let log = m.log(&s);
    let at = log.iter().position(|e| match &e.event {
        Event::ToolResult(r) => {
            r.content
                == [Block::text(
                    "Plan approved. Plan mode is off; carry it out from your next step.",
                )]
        }
        _ => false,
    });
    let at = at.expect("the approved plan's result");
    let after = log[at..].iter().find_map(|e| match &e.event {
        Event::SessionStatus(st) => st.mode.clone(),
        _ => None,
    });
    let before = log[..at].iter().rev().find_map(|e| match &e.event {
        Event::SessionStatus(st) => st.mode.clone(),
        _ => None,
    });
    assert_eq!((before, after), (Some(Mode::Plan), Some(Mode::Normal)));
    m.run();
    let write = results(&m, &s).pop().expect("the write's result");
    assert_eq!(write.error, None, "the write runs: {write:?}");
    assert_eq!(fs.get("f1", "a.txt").as_deref(), Some("x"));
}
