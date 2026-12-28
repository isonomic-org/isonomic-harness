// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ask widgets through the host (`docs/ask.md`): the app registers ask
//! tools as client tools, the chat preset keeps the four it lists, a bad
//! call never reaches the app, a good one stays open across a disconnect,
//! turning `[ask]` off leaves `ask_user` working, and only a caller that
//! may decide answers.

use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::*;
use harness_host::*;

const FORM: &str =
    r#"{"title": "Book the table", "fields": [{"name": "name", "label": "Name", "kind": "text"}]}"#;
const BAD_FORM: &str = r#"{"title": "Book the table", "fields": []}"#;
const ANSWER: &str = r#"{"answered":true,"values":{"name":"Ana"}}"#;
const LISTED: [&str; 4] = ["ask_form", "ask_decisions", "ask_time_slot", "ask_period"];

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn setup(preset: &str) -> (MemoryHost, Caller, SessionId) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = session(&m, &a, preset);
    (m, a, s)
}

/// A session of `preset` whose app registered every ask spec.
fn session(m: &MemoryHost, a: &Caller, preset: &str) -> SessionId {
    let options = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(a, &PresetId::from(preset), options))
        .unwrap();
    let specs = ASK_SPECS.iter().map(ask_tool_spec).collect();
    m.block_on(m.host.register_client_tools(a, &s, specs))
        .unwrap();
    s
}

/// The ask tools the latest request offered.
fn offered(m: &MemoryHost, s: &SessionId) -> Vec<String> {
    let log = m.log(s);
    let tools = log.iter().rev().find_map(|e| match &e.event {
        Event::StepStart(st) => st.tools.clone(),
        _ => None,
    });
    let known = |t: &ToolSpec| ask::ask_spec(&t.name).is_some();
    let tools = tools.unwrap_or_default().into_iter().filter(known);
    tools.map(|t| t.name).collect()
}

fn results(m: &MemoryHost, s: &SessionId) -> Vec<ToolResult> {
    let log = m.log(s);
    let results = log.iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    results.collect()
}

fn text_of(r: &ToolResult) -> String {
    let texts = r.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

#[test]
fn chat_keeps_the_listed_ask_tools_and_an_ask_survives_a_short_disconnect() {
    let (m, a, s) = setup("chat");
    m.model.calls(&[("ask_form", FORM)]);
    m.block_on(m.host.send(&a, &s, text("Book a table.")))
        .unwrap();
    assert_eq!(offered(&m, &s), LISTED);
    let call = m.clients.invoked.lock().unwrap().last().unwrap().2.clone();
    assert_eq!(
        (call.tool.as_str(), call.kind),
        ("ask_form", ToolKind::Client)
    );
    assert!(results(&m, &s).is_empty(), "the ask is open");

    // The window closes for nine minutes: awaiting client, then active,
    // and the ask is still open.
    m.disconnect("chat");
    let snap = m.block_on(m.host.open_session(&a, &s)).unwrap();
    assert_eq!(snap.summary.status, Status::AwaitingClient);
    assert_eq!(snap.awaiting_client, vec![call.call.clone()]);
    m.advance(540_000);
    assert!(results(&m, &s).is_empty());
    m.reconnect("chat");
    let snap = m.block_on(m.host.open_session(&a, &s)).unwrap();
    assert_eq!(snap.summary.status, Status::Active);

    m.model.text("Booked under Ana.");
    m.model.text("Table booking");
    let answer = ClientOutcome::Ok(vec![Block::text(ANSWER)]);
    // An answer with values is the person's: the window mints a token.
    let t = m.result_action(&a, &s, &call.call);
    m.block_on(
        m.host
            .client_tool_result(&a, &s, &call.call, answer, Some(t)),
    )
    .unwrap();
    let r = &results(&m, &s)[0];
    assert_eq!(
        (r.outcome.clone(), text_of(r)),
        (ToolOutcome::Ok, ANSWER.to_owned())
    );
    assert!(m.log(&s).iter().any(|e| e.event.type_name() == "turn.end"));
}

#[test]
fn a_malformed_ask_never_reaches_the_app() {
    let (m, a, s) = setup("chat");
    m.model.calls(&[("ask_form", BAD_FORM)]);
    m.model.calls(&[("ask_form", BAD_FORM)]);
    m.model.text("What name is the booking under?");
    m.model.text("Table booking");
    m.block_on(m.host.send(&a, &s, text("Book a table.")))
        .unwrap();
    assert!(m.clients.invoked.lock().unwrap().is_empty());
    let rs = results(&m, &s);
    assert_eq!(rs.len(), 2);
    assert_eq!(text_of(&rs[0]), "ask_form: fields needs at least 1 items");
    assert_eq!(text_of(&rs[1]), "Ask in words instead.");
    for r in &rs {
        assert_eq!(r.outcome, ToolOutcome::Error);
        assert_eq!(r.error.as_ref().unwrap().code, "ask.invalid");
    }
    // An unreadable answer is the app's own error, recorded as sent.
    m.model.calls(&[("ask_form", FORM)]);
    m.model.text("What name is the booking under?");
    m.block_on(m.host.send(&a, &s, text("Try the form again.")))
        .unwrap();
    let call = m.clients.invoked.lock().unwrap().last().unwrap().2.clone();
    let said = "The answer could not be read; ask in words.";
    let unreadable = ClientOutcome::Error(
        ErrorInfo::new("ask.unreadable", said),
        vec![Block::text(said)],
    );
    m.block_on(
        m.host
            .client_tool_result(&a, &s, &call.call, unreadable, None),
    )
    .unwrap();
    let r = results(&m, &s).pop().unwrap();
    assert_eq!(r.outcome, ToolOutcome::Error);
    assert_eq!(r.error.unwrap().code, "ask.unreadable");
}

#[test]
fn turning_ask_off_removes_the_ask_tools_and_ask_user_still_works() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let (chat, _) = harness_preset::builtin("chat").unwrap();
    let off = chat
        .replace("id = \"chat\"", "id = \"chat-plain\"")
        .replace("[ask]\n", "[ask]\nenabled = false\n");
    assert!(off.contains("enabled = false"));
    m.block_on(m.host.put_preset(&a, off)).unwrap();
    let s = session(&m, &a, "chat-plain");
    m.model
        .calls(&[("ask_user", "{\"prompt\":\"Which day?\"}")]);
    m.block_on(m.host.send(&a, &s, text("Plan a meeting.")))
        .unwrap();
    assert!(offered(&m, &s).is_empty());
    let all = m.log(&s).iter().rev().find_map(|e| match &e.event {
        Event::StepStart(st) => st.tools.clone(),
        _ => None,
    });
    assert!(all.unwrap().iter().any(|t| t.name == "ask_user"));
    let open = m.block_on(m.host.open_session(&a, &s)).unwrap().questions;
    assert_eq!(open.len(), 1, "ask_user raised its question");
    let answer = AnswerInput {
        selected: Vec::new(),
        text: Some("Wednesday".into()),
        skipped: false,
    };
    m.model.text("Wednesday it is.");
    m.model.text("Meeting day");
    let t = m.answer_action(&a, &s, &open[0]);
    m.block_on(m.host.answer_question(&a, &s, &open[0], answer, Some(t)))
        .unwrap();
    let r = results(&m, &s).pop().unwrap();
    assert_eq!(
        (r.outcome.clone(), text_of(&r)),
        (ToolOutcome::Ok, "Wednesday".to_owned())
    );

    // The same registration on the chat preset is offered.
    let on = session(&m, &a, "chat");
    m.model.text("Hello.");
    m.model.text("Greeting");
    m.block_on(m.host.send(&a, &on, text("Hi."))).unwrap();
    assert_eq!(offered(&m, &on), LISTED);
}

#[test]
fn only_a_caller_that_may_decide_answers_a_question() {
    let (m, a, s) = setup("chat");
    m.model
        .calls(&[("ask_user", "{\"prompt\":\"Which day?\"}")]);
    m.block_on(m.host.send(&a, &s, text("Plan a meeting.")))
        .unwrap();
    let id = m.block_on(m.host.open_session(&a, &s)).unwrap().questions[0].clone();
    let answer = AnswerInput {
        selected: Vec::new(),
        text: Some("Friday".into()),
        skipped: false,
    };
    let answers = |m: &MemoryHost| {
        let log = m.log(&s);
        log.iter()
            .filter(|e| e.event.type_name() == "answer")
            .count()
    };
    // A View or third-party code of the owning app is refused, as for
    // approvals, and nothing is written.
    for kind in [AppKind::View, AppKind::ThirdParty] {
        let other = Caller::app("chat", kind);
        let t = Some(m.answer_action(&other, &s, &id));
        assert_eq!(
            m.block_on(m.host.answer_question(&other, &s, &id, answer.clone(), t)),
            Err(HostError::NotAllowedToDecide)
        );
    }
    assert_eq!(answers(&m), 0);
    // Another app learns nothing.
    let stranger = m.caller(&m.app_token("docs", AppKind::FirstParty));
    let t = Some(m.answer_action(&stranger, &s, &id));
    assert_eq!(
        m.block_on(
            m.host
                .answer_question(&stranger, &s, &id, answer.clone(), t)
        ),
        Err(HostError::NotFound)
    );
    // The owning first-party app answers.
    m.model.text("Friday it is.");
    m.model.text("Meeting day");
    let t = Some(m.answer_action(&a, &s, &id));
    m.block_on(m.host.answer_question(&a, &s, &id, answer.clone(), t))
        .unwrap();
    assert_eq!(answers(&m), 1);

    // So does the shell.
    m.model
        .calls(&[("ask_user", "{\"prompt\":\"Which time?\"}")]);
    m.block_on(m.host.send(&a, &s, text("And the time?")))
        .unwrap();
    let id = m.block_on(m.host.open_session(&a, &s)).unwrap().questions[0].clone();
    let shell = m.caller(&m.shell_token());
    m.model.text("Noted.");
    let t = Some(m.answer_action(&shell, &s, &id));
    m.block_on(m.host.answer_question(&shell, &s, &id, answer, t))
        .unwrap();
    assert_eq!(answers(&m), 2);
}
