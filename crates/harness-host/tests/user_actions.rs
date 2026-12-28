// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! User-action tokens for approvals, through MemoryHost: one pending
//! approval, one session, one decider, one decision.

use harness_core::*;
use harness_host::*;

struct Bed {
    m: MemoryHost,
    chat: Caller,
    shell: Caller,
    s: SessionId,
    id: ApprovalId,
}

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

/// A session of `chat` with a client tool call waiting for approval.
fn bed() -> Bed {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    let opts = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(&chat, &PresetId::from("test"), opts))
        .unwrap();
    let id = ask(&m, &chat, &s);
    Bed {
        m,
        chat,
        shell,
        s,
        id,
    }
}

fn ask(m: &MemoryHost, c: &Caller, s: &SessionId) -> ApprovalId {
    m.block_on(m.host.register_client_tools(
        c,
        s,
        vec![ToolSpec {
            name: "post".into(),
            description: "Post a message.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Client,
            effects: vec![Effect::ActsOutward],
            concurrency: Concurrency::Serial,
            scope: None,
        }],
    ))
    .unwrap();
    m.model.calls(&[("post", "{\"text\":\"hi\"}")]);
    m.block_on(m.host.send(c, s, text("Post hi."))).unwrap();
    let pending = m.block_on(m.host.list_approvals(c)).unwrap();
    let p = pending.iter().find(|p| &p.session == s).unwrap();
    p.request.approval.clone()
}

impl Bed {
    fn decide(&self, c: &Caller, t: &UserActionToken) -> Result<(), HostError> {
        let d = DecisionInput::Deny;
        let t = Some(t.clone());
        self.m.block_on(
            self.m
                .host
                .decide_approval(c, &self.s, &self.id, d, None, t),
        )
    }

    fn verifies(&self, c: &Caller, t: &UserActionToken) -> bool {
        self.m.scopes.verify_user_action(c, t, &self.s, &self.id)
    }

    fn pending(&self) -> bool {
        let all = self.m.block_on(self.m.host.list_approvals(&self.shell));
        all.unwrap().iter().any(|p| p.session == self.s)
    }
}

#[test]
fn nothing_is_minted_for_an_unknown_approval_another_apps_session_or_a_decided_one() {
    let b = bed();
    // An approval id the session never asked for.
    let unknown = ApprovalId::from("apv_0099");
    let t = b.m.user_action(&b.shell, &b.s, &unknown);
    assert!(!b.m.scopes.verify_user_action(&b.shell, &t, &b.s, &unknown));
    // Another app's session: docs may not decide chat's approval.
    let docs = b.m.caller(&b.m.app_token("docs", AppKind::FirstParty));
    let t = b.m.user_action(&docs, &b.s, &b.id);
    assert_eq!(b.decide(&docs, &t), Err(HostError::NotFound));
    assert!(!b.verifies(&docs, &t));
    // A View may not decide either.
    let view = Caller::app("chat", AppKind::View);
    let t = b.m.user_action(&view, &b.s, &b.id);
    assert!(!b.verifies(&view, &t));
    // Decided: a token minted afterwards decides nothing.
    let t = b.m.user_action(&b.shell, &b.s, &b.id);
    b.decide(&b.shell, &t).unwrap();
    let late = b.m.user_action(&b.shell, &b.s, &b.id);
    assert!(!b.verifies(&b.shell, &late));
}

#[test]
fn a_token_minted_before_its_approval_is_pending_decides_nothing() {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let opts = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(&chat, &PresetId::from("test"), opts))
        .unwrap();
    let early = m.user_action(&chat, &s, &ApprovalId::from("apv_0001"));
    let id = ask(&m, &chat, &s);
    assert_eq!(id, ApprovalId::from("apv_0001"));
    let got =
        m.block_on(
            m.host
                .decide_approval(&chat, &s, &id, DecisionInput::Allow, None, Some(early)),
        );
    assert_eq!(got, Err(HostError::MissingUserAction));
}

#[test]
fn a_token_works_only_for_its_own_decider() {
    let b = bed();
    let for_shell = b.m.user_action(&b.shell, &b.s, &b.id);
    assert_eq!(
        b.decide(&b.chat, &for_shell),
        Err(HostError::MissingUserAction)
    );
    let for_chat = b.m.user_action(&b.chat, &b.s, &b.id);
    assert_eq!(
        b.decide(&b.shell, &for_chat),
        Err(HostError::MissingUserAction)
    );
    assert!(b.pending(), "a refused token decides nothing");
    // Neither refusal spent the token.
    b.decide(&b.chat, &for_chat).unwrap();
    assert!(!b.pending());
}

#[test]
fn a_token_is_spent_by_one_decision_and_its_siblings_are_void() {
    let b = bed();
    let t = b.m.user_action(&b.shell, &b.s, &b.id);
    let sibling = b.m.user_action(&b.chat, &b.s, &b.id);
    b.decide(&b.shell, &t).unwrap();
    assert_eq!(b.decide(&b.shell, &t), Err(HostError::AlreadyDecided));
    assert!(!b.verifies(&b.shell, &t), "spent");
    assert!(!b.verifies(&b.chat, &sibling), "void once decided");
}

#[test]
fn a_token_is_void_once_its_approval_ends_without_a_decision() {
    // A cancelled turn.
    let b = bed();
    let t = b.m.user_action(&b.shell, &b.s, &b.id);
    b.m.block_on(b.m.host.cancel(&b.chat, &b.s)).unwrap();
    assert!(!b.pending());
    assert!(!b.verifies(&b.shell, &t));
    // A timeout: the test preset waits a minute.
    let b = bed();
    let t = b.m.user_action(&b.shell, &b.s, &b.id);
    b.m.advance(60_001);
    assert!(!b.pending());
    assert!(!b.verifies(&b.shell, &t));
    // A purge.
    let b = bed();
    let t = b.m.user_action(&b.shell, &b.s, &b.id);
    b.m.block_on(b.m.host.purge(&b.shell, &AppId::from("chat")))
        .unwrap();
    assert!(!b.verifies(&b.shell, &t));
}

#[test]
fn a_token_built_from_the_ids_decides_nothing() {
    let b = bed();
    let real = b.m.user_action(&b.shell, &b.s, &b.id);
    for guess in [
        format!("ua:{:?}:{}:{}", b.shell.scope, b.s, b.id),
        format!("ua:Shell:{}:{}", b.s, b.id),
        format!("ua-1-{}-{}", b.s, b.id),
    ] {
        let t = UserActionToken(guess);
        assert_eq!(b.decide(&b.shell, &t), Err(HostError::MissingUserAction));
    }
    assert!(b.pending());
    b.decide(&b.shell, &real).unwrap();
}

#[test]
fn a_decision_refused_for_its_size_spends_no_token() {
    let b = bed();
    let t = b.m.user_action(&b.shell, &b.s, &b.id);
    let long = DecisionInput::Text("x".repeat(MESSAGE_MAX));
    let sent = (b.m.host).decide_approval(&b.shell, &b.s, &b.id, long, None, Some(t.clone()));
    let refused = b.m.block_on(sent);
    assert!(
        matches!(refused, Err(HostError::InvalidInput(_))),
        "{refused:?}"
    );
    assert!(b.pending());
    assert_eq!(b.decide(&b.shell, &t), Ok(()));
    assert!(!b.pending());
}
