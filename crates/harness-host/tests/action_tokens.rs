// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! User-action tokens for ask answers: an answer that carries values is
//! the person's, so it needs a token minted for that open call; one that
//! asserts nothing for the person (skipped, moved on, unreadable) needs
//! none, and neither does any other client tool's result.

use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::*;
use harness_host::*;

const FORM: &str =
    r#"{"title": "Book the table", "fields": [{"name": "name", "label": "Name", "kind": "text"}]}"#;
const ANSWER: &str = r#"{"answered":true,"values":{"name":"Ana"}}"#;
const SKIPPED: &str = r#"{"answered":false,"reason":"skipped"}"#;

struct Bed {
    m: MemoryHost,
    chat: Caller,
    s: SessionId,
}

fn bed() -> Bed {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let opts = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(&chat, &PresetId::from("chat"), opts))
        .unwrap();
    let mut specs: Vec<ToolSpec> = ASK_SPECS.iter().map(ask_tool_spec).collect();
    specs.push(ToolSpec {
        name: "insert_block".into(),
        description: "Insert a block.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    });
    m.block_on(m.host.register_client_tools(&chat, &s, specs))
        .unwrap();
    Bed { m, chat, s }
}

impl Bed {
    /// The model calls `tool`; its call, open with the app.
    fn call(&self, tool: &str, input: &str) -> CallId {
        self.m.model.calls(&[(tool, input)]);
        self.m.model.text("Thanks.");
        self.m.model.text("A title");
        let input = Input {
            content: vec![Block::text("Go.")],
            ..Input::default()
        };
        self.m
            .block_on(self.m.host.send(&self.chat, &self.s, input))
            .unwrap();
        let log = self.m.log(&self.s);
        let last = log.iter().rev().find_map(|e| match &e.event {
            Event::ToolCall(c) => Some(c.call.clone()),
            _ => None,
        });
        last.unwrap()
    }

    fn result(
        &self,
        call: &CallId,
        text: &str,
        token: Option<UserActionToken>,
    ) -> Result<(), HostError> {
        let out = ClientOutcome::Ok(vec![Block::text(text)]);
        self.m.block_on(
            self.m
                .host
                .client_tool_result(&self.chat, &self.s, call, out, token),
        )
    }

    fn answered(&self, call: &CallId) -> bool {
        self.m
            .log(&self.s)
            .iter()
            .any(|e| matches!(&e.event, Event::ToolResult(r) if &r.call == call))
    }
}

#[test]
fn an_answer_with_values_needs_a_token_for_its_call() {
    let b = bed();
    let call = b.call("ask_form", FORM);
    assert_eq!(
        b.result(&call, ANSWER, None),
        Err(HostError::MissingUserAction)
    );
    let forged = UserActionToken(format!("ua-1-{call}"));
    assert_eq!(
        b.result(&call, ANSWER, Some(forged)),
        Err(HostError::MissingUserAction)
    );
    assert!(!b.answered(&call), "still open");
    let t = b.m.result_action(&b.chat, &b.s, &call);
    assert_eq!(b.result(&call, ANSWER, Some(t.clone())), Ok(()));
    assert!(b.answered(&call));
    // Spent, and the call is closed.
    assert!(!b
        .m
        .scopes
        .verify_action(&b.chat, &t, &b.s, &user_actions::Target::Result(call)));
}

#[test]
fn an_answer_that_asserts_nothing_for_the_person_needs_none() {
    let b = bed();
    let call = b.call("ask_form", FORM);
    assert_eq!(b.result(&call, SKIPPED, None), Ok(()));
    assert!(b.answered(&call));
    let call = b.call("ask_form", FORM);
    let err = ErrorInfo::new("ask.unreadable", "The answer could not be read.");
    let out = ClientOutcome::Error(err, Vec::new());
    let r =
        b.m.block_on(b.m.host.client_tool_result(&b.chat, &b.s, &call, out, None));
    assert_eq!(r, Ok(()));
}

#[test]
fn values_beside_or_inside_an_unanswered_block_still_need_a_token() {
    let b = bed();
    let call = b.call("ask_form", FORM);
    let mixed = ClientOutcome::Ok(vec![Block::text(SKIPPED), Block::text(ANSWER)]);
    let r = b.m.block_on(
        b.m.host
            .client_tool_result(&b.chat, &b.s, &call, mixed, None),
    );
    assert_eq!(r, Err(HostError::MissingUserAction));
    let inside = r#"{"answered":false,"values":{"name":"Ana"}}"#;
    assert_eq!(
        b.result(&call, inside, None),
        Err(HostError::MissingUserAction)
    );
    let empty = ClientOutcome::Ok(Vec::new());
    let r = b.m.block_on(
        b.m.host
            .client_tool_result(&b.chat, &b.s, &call, empty, None),
    );
    assert_eq!(r, Err(HostError::MissingUserAction));
    assert!(!b.answered(&call), "still open");
}

#[test]
fn another_client_tools_result_needs_no_token() {
    let b = bed();
    let call = b.call("insert_block", "{}");
    assert_eq!(b.result(&call, "Inserted.", None), Ok(()));
}

#[test]
fn a_token_answers_only_its_own_call_and_only_for_its_minter() {
    let b = bed();
    let call = b.call("ask_form", FORM);
    let other = CallId::from("cal_9999");
    let wrong = b.m.result_action(&b.chat, &b.s, &other);
    assert_eq!(
        b.result(&call, ANSWER, Some(wrong)),
        Err(HostError::MissingUserAction)
    );
    let shell = b.m.caller(&b.m.shell_token());
    let for_shell = b.m.result_action(&shell, &b.s, &call);
    assert_eq!(
        b.result(&call, ANSWER, Some(for_shell)),
        Err(HostError::MissingUserAction),
        "minted for the shell, sent by the app"
    );
    // A token for an approval or a question never answers a call.
    let t = b.m.result_action(&b.chat, &b.s, &call);
    assert!(!b
        .m
        .scopes
        .verify_answer_action(&b.chat, &t, &b.s, &QuestionId::from(call.as_str())));
    assert_eq!(b.result(&call, ANSWER, Some(t)), Ok(()));
}

#[test]
fn a_token_minted_before_the_call_is_open_answers_nothing() {
    let b = bed();
    let early = b.m.result_action(&b.chat, &b.s, &CallId::from("cal_0001"));
    let call = b.call("ask_form", FORM);
    assert_eq!(call.as_str(), "cal_0001");
    assert_eq!(
        b.result(&call, ANSWER, Some(early)),
        Err(HostError::MissingUserAction)
    );
}

#[test]
fn a_late_answer_with_values_is_dropped_and_audited_with_no_token() {
    let b = bed();
    let call = b.call("ask_form", FORM);
    let t = b.m.result_action(&b.chat, &b.s, &call);
    assert_eq!(b.result(&call, ANSWER, Some(t)), Ok(()));
    // Closed: a second answer, and one for a call never recorded, are
    // late. Neither asks for a token, and neither reaches the loop.
    let before = b.m.log(&b.s).len();
    assert_eq!(b.result(&call, ANSWER, None), Ok(()));
    let unknown = CallId::from("cal_0042");
    assert_eq!(b.result(&unknown, ANSWER, None), Ok(()));
    assert_eq!(b.m.log(&b.s).len(), before, "nothing was taken");
    let audit = b.m.block_on(b.m.host.activity(&Caller::shell(), None));
    let late: Vec<_> = (audit.unwrap().into_iter())
        .filter(|r| r.kind == "tool.result.late")
        .filter_map(|r| r.call)
        .collect();
    assert_eq!(late, vec![call, unknown]);
}
