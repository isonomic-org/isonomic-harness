// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! User-action tokens for answers, through MemoryHost: one open question,
//! one session, one caller, one answer.

use harness_core::*;
use harness_host::*;

struct Bed {
    m: MemoryHost,
    chat: Caller,
    shell: Caller,
    s: SessionId,
    q: QuestionId,
}

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn answer() -> AnswerInput {
    AnswerInput {
        selected: Vec::new(),
        text: Some("Friday".into()),
        skipped: false,
    }
}

/// A session of `chat` whose turn asks the person a question.
fn bed() -> Bed {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    let opts = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(&chat, &PresetId::from("chat"), opts))
        .unwrap();
    m.model
        .calls(&[("ask_user", "{\"prompt\":\"Which day?\"}")]);
    m.block_on(m.host.send(&chat, &s, text("Plan a meeting.")))
        .unwrap();
    let q = m
        .block_on(m.host.open_session(&chat, &s))
        .unwrap()
        .questions[0]
        .clone();
    Bed {
        m,
        chat,
        shell,
        s,
        q,
    }
}

impl Bed {
    fn answer(&self, c: &Caller, t: Option<&UserActionToken>) -> Result<(), HostError> {
        let t = t.cloned();
        let a = self
            .m
            .host
            .answer_question(c, &self.s, &self.q, answer(), t);
        self.m.block_on(a)
    }

    fn mint(&self, c: &Caller) -> UserActionToken {
        self.m.answer_action(c, &self.s, &self.q)
    }

    fn verifies(&self, c: &Caller, t: &UserActionToken) -> bool {
        (self.m.scopes).verify_answer_action(c, t, &self.s, &self.q)
    }

    fn answers(&self) -> usize {
        let log = self.m.log(&self.s);
        let n = log.iter().filter(|e| e.event.type_name() == "answer");
        n.count()
    }
}

#[test]
fn an_answer_needs_a_verified_token_and_nothing_is_written_without_one() {
    let b = bed();
    assert_eq!(b.answer(&b.chat, None), Err(HostError::MissingUserAction));
    let forged = UserActionToken("ua:forged".into());
    let refused = Err(HostError::MissingUserAction);
    assert_eq!(b.answer(&b.chat, Some(&forged)), refused);
    // A token built from the ids answers nothing.
    for guess in [
        format!("ua:{:?}:{}:{}", b.chat.scope, b.s, b.q),
        format!("ua-1-{}-{}", b.s, b.q),
    ] {
        let t = UserActionToken(guess);
        assert_eq!(b.answer(&b.chat, Some(&t)), refused);
    }
    assert_eq!(b.answers(), 0);
    let t = b.mint(&b.chat);
    b.answer(&b.chat, Some(&t)).unwrap();
    assert_eq!(b.answers(), 1);
}

#[test]
fn nothing_is_minted_for_an_unknown_question_another_apps_session_or_an_answered_one() {
    let b = bed();
    let unknown = QuestionId::from("qst_0099");
    let t = b.m.answer_action(&b.shell, &b.s, &unknown);
    assert!(!b
        .m
        .scopes
        .verify_answer_action(&b.shell, &t, &b.s, &unknown));
    let docs = b.m.caller(&b.m.app_token("docs", AppKind::FirstParty));
    let t = b.mint(&docs);
    assert!(!b.verifies(&docs, &t));
    let view = Caller::app("chat", AppKind::View);
    let t = b.mint(&view);
    assert!(!b.verifies(&view, &t));
    let t = b.mint(&b.shell);
    b.answer(&b.shell, Some(&t)).unwrap();
    let late = b.mint(&b.shell);
    assert!(!b.verifies(&b.shell, &late));
}

#[test]
fn a_token_answers_only_for_its_own_caller_once() {
    let b = bed();
    let for_shell = b.mint(&b.shell);
    let for_chat = b.mint(&b.chat);
    let refused = Err(HostError::MissingUserAction);
    assert_eq!(b.answer(&b.chat, Some(&for_shell)), refused);
    assert_eq!(b.answer(&b.shell, Some(&for_chat)), refused);
    assert_eq!(b.answers(), 0);
    b.answer(&b.chat, Some(&for_chat)).unwrap();
    assert!(!b.verifies(&b.chat, &for_chat), "spent");
    assert!(!b.verifies(&b.shell, &for_shell), "void once answered");
    // The question is gone, so a second answer finds nothing.
    assert_eq!(b.answer(&b.chat, Some(&for_chat)), Err(HostError::NotFound));
}

#[test]
fn an_approvals_token_answers_nothing() {
    let b = bed();
    let refused = Err(HostError::MissingUserAction);
    // One minted for the question's id as if it were an approval.
    let as_approval = ApprovalId::from(b.q.as_str());
    let t = b.m.user_action(&b.chat, &b.s, &as_approval);
    assert_eq!(b.answer(&b.chat, Some(&t)), refused);

    // One that is good for an approval pending in another session.
    let (m, chat) = (&b.m, &b.chat);
    let made = m
        .host
        .create_session(chat, &PresetId::from("test"), CreateOptions::default());
    let other = m.block_on(made).unwrap();
    let post = ToolSpec {
        name: "post".into(),
        description: "Post a message.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![Effect::ActsOutward],
        concurrency: Concurrency::Serial,
        scope: None,
    };
    m.block_on(m.host.register_client_tools(chat, &other, vec![post]))
        .unwrap();
    m.model.calls(&[("post", "{\"text\":\"hi\"}")]);
    m.block_on(m.host.send(chat, &other, text("Post hi.")))
        .unwrap();
    let pending = m.block_on(m.host.list_approvals(chat)).unwrap();
    let approval = pending[0].request.approval.clone();
    let live = m.user_action(chat, &other, &approval);
    assert_eq!(b.answer(chat, Some(&live)), refused);
    // It is still good for its approval: the refused answer spent nothing.
    let deny = DecisionInput::Deny;
    let decided = (m.host).decide_approval(chat, &other, &approval, deny, None, Some(live));
    assert_eq!(m.block_on(decided), Ok(()));
}

#[test]
fn an_answer_refused_for_its_size_spends_no_token() {
    let b = bed();
    let t = b.mint(&b.chat);
    let long = AnswerInput {
        selected: Vec::new(),
        text: Some("x".repeat(MESSAGE_MAX)),
        skipped: false,
    };
    let sent = (b.m.host).answer_question(&b.chat, &b.s, &b.q, long, Some(t.clone()));
    let refused = b.m.block_on(sent);
    assert!(
        matches!(refused, Err(HostError::InvalidInput(_))),
        "{refused:?}"
    );
    assert_eq!(b.answer(&b.chat, Some(&t)), Ok(()));
}

#[test]
fn a_token_is_void_once_its_question_closes_without_an_answer() {
    // A cancelled turn.
    let b = bed();
    let t = b.mint(&b.shell);
    b.m.block_on(b.m.host.cancel(&b.chat, &b.s)).unwrap();
    let open = b.m.block_on(b.m.host.open_session(&b.chat, &b.s)).unwrap();
    assert!(open.questions.is_empty(), "{:?}", open.questions);
    assert!(!b.verifies(&b.shell, &t));
    // A purge.
    let b = bed();
    let t = b.mint(&b.shell);
    b.m.block_on(b.m.host.purge(&b.shell, &AppId::from("chat")))
        .unwrap();
    assert!(!b.verifies(&b.shell, &t));
}
