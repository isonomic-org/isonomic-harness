// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Input too long for the session log: a message or an answer over
//! `MESSAGE_MAX` is refused with `InvalidInput` and the session goes on;
//! an event that would still be longer than the log reads back (a model
//! reply that long) is never written, and the session faults as for a
//! refused append, its log still readable.

use harness_core::*;
use harness_host::*;
use harness_log::{decode, encode, LINE_MAX};

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn setup() -> (MemoryHost, Caller, SessionId) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("chat"), CreateOptions::default()),
        )
        .unwrap();
    (m, a, s)
}

fn refused(r: Result<impl std::fmt::Debug, HostError>) -> String {
    match r {
        Err(HostError::InvalidInput(why)) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_message_over_the_bound_is_refused_and_the_session_goes_on() {
    let (m, a, s) = setup();
    let before = m.log(&s).len();
    // The JSON of one text block is its text and 27 bytes around it.
    let long = "x".repeat(MESSAGE_MAX - 26);
    let why = refused(m.block_on(m.host.send(&a, &s, text(&long))));
    assert!(why.starts_with("The message takes"), "{why}");
    assert!(why.ends_with(&format!("more than the {MESSAGE_MAX} allowed.")));
    // Text that escapes counts as it is written.
    let quotes = "\"".repeat(MESSAGE_MAX / 2);
    refused(m.block_on(m.host.send(&a, &s, text(&quotes))));
    assert_eq!(m.log(&s).len(), before);

    m.model.text("Hello.");
    m.model.text("Greeting");
    m.block_on(m.host.send(&a, &s, text(&long[1..]))).unwrap();
    assert!(m.log(&s).len() > before);
}

#[test]
fn an_answer_over_the_bound_is_refused_and_a_shorter_one_is_taken() {
    let (m, a, s) = setup();
    m.model
        .calls(&[("ask_user", "{\"prompt\":\"Which day?\"}")]);
    m.block_on(m.host.send(&a, &s, text("Plan a meeting.")))
        .unwrap();
    let id = m.block_on(m.host.open_session(&a, &s)).unwrap().questions[0].clone();
    let answer = |t: String| AnswerInput {
        selected: Vec::new(),
        text: Some(t),
        skipped: false,
    };
    let long = answer("x".repeat(MESSAGE_MAX));
    let t = m.answer_action(&a, &s, &id);
    let got = m.host.answer_question(&a, &s, &id, long, Some(t.clone()));
    let why = refused(m.block_on(got));
    assert!(why.starts_with("The answer takes"), "{why}");
    m.model.text("Wednesday it is.");
    m.block_on(
        m.host
            .answer_question(&a, &s, &id, answer("Wednesday".into()), Some(t)),
    )
    .unwrap();
}

#[test]
fn an_event_too_long_for_the_log_is_not_written_and_faults_the_session() {
    let (m, a, s) = setup();
    // A reply longer than a log line, from the model; in a code block,
    // where a repeating text is not stopped.
    m.model.text(&format!("```\n{}", "x".repeat(LINE_MAX)));
    let _ = m.block_on(m.host.send(&a, &s, text("Hi.")));

    let log = m.log(&s);
    assert!(log.iter().all(|e| !matches!(e.event, Event::Assistant(_))));
    assert!(log.iter().any(|e| matches!(
        &e.event,
        Event::SessionStatus(st) if st.status == Status::Failed
    )));
    let faults: Vec<AuditRecord> = m
        .block_on(m.host.activity(&Caller::shell(), None))
        .unwrap()
        .into_iter()
        .filter(|r| r.kind == "session.fault")
        .collect();
    assert_eq!(faults.len(), 1);
    let detail = &faults[0].detail;
    assert!(detail.starts_with("store.append"), "{detail}");
    assert!(detail.contains("(assistant)"), "{detail}");
    assert!(detail.contains(&format!("more than the {LINE_MAX} a log line may")));
    // What was written reads back.
    assert_eq!(decode(&encode(&log)).unwrap().events, log);
    assert_eq!(
        m.block_on(m.host.send(&a, &s, text("Again."))),
        Err(HostError::SessionFailed)
    );
}

#[test]
fn an_approval_answer_or_a_client_error_over_the_bound_is_refused() {
    let (m, a, s) = setup();
    let shell = m.caller(&m.shell_token());
    let long = "y".repeat(MESSAGE_MAX);
    let answer = DecisionInput::Text(long.clone());
    let id = ApprovalId::from("apv_0001");
    let why = refused(m.block_on(m.host.decide_approval(&shell, &s, &id, answer, None, None)));
    assert!(why.starts_with("The answer takes"), "{why}");
    let err = ErrorInfo::new("app.failed", &long);
    let outcome = ClientOutcome::Error(err, Vec::new());
    let call = CallId::from("cal_0001");
    let why = refused(m.block_on(m.host.client_tool_result(&a, &s, &call, outcome, None)));
    assert!(why.starts_with("The error takes"), "{why}");
}

#[test]
fn client_tool_specs_or_a_preset_over_the_bound_are_refused() {
    let (m, a, s) = setup();
    let spec = |description: String| ToolSpec {
        name: "insert_block".into(),
        description,
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![],
        concurrency: Concurrency::Serial,
        scope: None,
    };
    let long = "z".repeat(MESSAGE_MAX);
    let r = m.block_on(
        m.host
            .register_client_tools(&a, &s, vec![spec(long.clone())]),
    );
    match r {
        Err(HostError::InvalidTools(why)) => assert!(why.starts_with("The tool list takes")),
        other => panic!("{other:?}"),
    }
    // Specs that fit are taken as before.
    let short = spec("Insert a block.".into());
    m.block_on(m.host.register_client_tools(&a, &s, vec![short]))
        .unwrap();
    let paths = |toml: String| match m.block_on(m.host.put_preset(&a, toml)) {
        Err(HostError::InvalidPreset(d)) => d.into_iter().map(|d| d.path).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(paths(format!("id = \"big\"\n# {long}\n")), [""]);
    // Escapes that a prompt decodes into longer JSON than the text: the
    // composed prompt is measured too.
    let head =
        "id = \"esc\"\nversion = 1\nname = \"E\"\nclass = \"interactive\"\n[persona]\nprompt = \"";
    let escapes = "\\e".repeat((MESSAGE_MAX - 2 * head.len() - 16) / 3);
    let toml = format!("{head}{escapes}\"\n");
    assert!(harness_log::json_len(&toml) <= MESSAGE_MAX);
    assert!(paths(toml).contains(&"prompt".to_string()));
}
