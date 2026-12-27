// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connectors kit over the scripted service: the listing, the checks
//! before a call, the routing, sign-in states, questions, a turn's
//! snapshot, cancels, and the connections suite.

use harness_core::contract::{check_tally, wait};
use harness_core::*;
use harness_toolkit::connectors::contract::{tally, Answers, Bench, Condition, CASES};
use harness_toolkit::connectors::ScriptedConnections;
use harness_toolkit::services::{ConnState, Connection, Connections, Operation};
use harness_toolkit::ConnectorsKit;
use harness_tools::{admit_form, AskField, AskForm, AskKind, AskReply, Kit, Tool, ToolCtx};
use harness_tools::{ToolDone, ToolOutput};
use std::sync::Arc;

fn schema(fields: &[(&str, &str)], required: &[&str]) -> Value {
    let props = fields
        .iter()
        .map(|(k, t)| (*k, Value::object([("type", Value::from(*t))])));
    Value::object([
        ("type", Value::from("object")),
        ("properties", Value::object(props)),
        (
            "required",
            Value::Array(required.iter().map(|r| Value::from(*r)).collect()),
        ),
    ])
}

fn op(name: &str, description: &str, schema: Value, reads_only: bool) -> Operation {
    Operation {
        name: name.into(),
        description: description.into(),
        input_schema: schema,
        reads_only,
    }
}

fn search() -> Operation {
    let s = schema(&[("q", "string"), ("limit", "integer")], &["q"]);
    op("search", "Find messages", s, true)
}

fn send() -> Operation {
    let s = schema(&[("to", "string"), ("body", "string")], &["to", "body"]);
    op("send", "Send a message", s, false)
}

/// The service with `mail-1`, Work mail: search and send.
fn mail() -> Arc<ScriptedConnections> {
    let svc = ScriptedConnections::new();
    let conn = Connection::new("mail-1", "Work mail", &["search", "send"]);
    svc.add("chat", conn, vec![search(), send()]);
    svc
}

/// The service with `notes-x`, Notes, unverified: list_notes reads only.
fn notes() -> Arc<ScriptedConnections> {
    let svc = ScriptedConnections::new();
    let mut conn = Connection::new("notes-x", "Notes", &["list_notes"]);
    conn.verified = false;
    let list = op("list_notes", "List notes", schema(&[], &[]), true);
    svc.add("chat", conn, vec![list]);
    svc
}

fn cx() -> ToolCtx {
    ToolCtx {
        result_cap: None,
        turn: Some(TurnId::new("trn_0001")),
        asker: None,
        approved: false,
        session: SessionId::from("ses_1"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 1_794_756_600_000,
        child: None,
    }
}

fn tool(svc: &Arc<ScriptedConnections>, name: &str) -> Arc<dyn Tool> {
    let kit = ConnectorsKit::new(svc.clone());
    let tools = kit.tools(
        &AppId::from("chat"),
        &SessionId::from("ses_1"),
        &SessionClass::Interactive,
    );
    tools
        .into_iter()
        .find(|t| t.spec().name == name)
        .expect("a connection tool")
}

fn run(t: &Arc<dyn Tool>, input: Value, cx: &ToolCtx) -> ToolDone {
    match wait(t.call(&input, cx)) {
        ToolOutput::Done(d) => d,
        other => panic!("{other:?}"),
    }
}

fn text(d: &ToolDone) -> String {
    match d.content.first() {
        Some(Block::Text { text }) => text.clone(),
        other => panic!("{other:?}"),
    }
}

fn code(d: &ToolDone) -> &str {
    d.error.as_ref().map_or("", |e| e.code.as_str())
}

fn on(conn: &str, operation: &str) -> Value {
    Value::object([
        ("connection", Value::from(conn)),
        ("operation", Value::from(operation)),
    ])
}

fn with_input(conn: &str, operation: &str, input: Value) -> Value {
    let mut v = on(conn, operation);
    if let Value::Object(m) = &mut v {
        m.insert("input".into(), input);
    }
    v
}

fn empty() -> Value {
    Value::object(Vec::<(String, Value)>::new())
}

// T-TLS-21-1
#[test]
fn connections_lists_one_line_per_operation() {
    let d = run(&tool(&mail(), "connections"), empty(), &cx());
    assert_eq!(
        text(&d),
        "mail-1: Work mail [ready]\n\
         mail-1.search (read): Find messages; fields: q string required, limit integer\n\
         mail-1.send (act): Send a message; fields: to string required, body string required"
    );
}

// T-TLS-21-2
#[test]
fn connections_pages_to_the_result_cap() {
    let svc = ScriptedConnections::new();
    let words = "x".repeat(100);
    let ops: Vec<Operation> = (0..100)
        .map(|i| op(&format!("op_{i:03}"), &words, schema(&[], &[]), true))
        .collect();
    let names: Vec<String> = ops.iter().map(|o| o.name.clone()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    svc.add("chat", Connection::new("big-1", "Big", &refs), ops);
    let mut c = cx();
    c.result_cap = Some(2_048);
    let list = tool(&svc, "connections");
    let part = |n: u64| run(&list, Value::object([("part", Value::from(n))]), &c);
    let (one, two) = (text(&part(1)), text(&part(2)));
    let n = one
        .rsplit(" of ")
        .next()
        .and_then(|t| t.split(';').next())
        .unwrap()
        .to_owned();
    assert!(one.len() <= 2_048 && two.len() <= 2_048);
    assert!(
        one.ends_with(&format!("part 1 of {n}; give part 2 for more")),
        "{one}"
    );
    assert!(
        two.ends_with(&format!("part 2 of {n}; give part 3 for more")),
        "{two}"
    );
    let lines = |t: &str| -> Vec<String> {
        t.lines()
            .filter(|l| l.starts_with("big-1."))
            .map(String::from)
            .collect()
    };
    let (a, b) = (lines(&one), lines(&two));
    assert!(a
        .iter()
        .chain(&b)
        .all(|l| l.len() > 100 && l.ends_with("fields: none")));
    assert!(a.iter().all(|l| !b.contains(l)));
}

// T-TLS-21-4
#[test]
fn unverified_connection_marks_every_operation_act() {
    let t = text(&run(&tool(&notes(), "connections"), empty(), &cx()));
    let mut lines = t.lines();
    assert_eq!(lines.next(), Some("notes-x: Notes [ready, unverified]"));
    assert!(lines
        .next()
        .unwrap()
        .starts_with("notes-x.list_notes (act):"));
}

// T-TLS-22-1
#[test]
fn read_tool_refuses_an_acting_operation() {
    let svc = mail();
    let d = run(&tool(&svc, "connection_read"), on("mail-1", "send"), &cx());
    assert_eq!(code(&d), "connection.denied");
    assert_eq!(
        text(&d),
        "\"send\" can change something in Work mail: use connection_act."
    );
    assert!(svc.calls().is_empty());
}

// T-TLS-22-2
#[test]
fn operation_schema_is_guarded_before_the_service() {
    let svc = mail();
    let input = with_input("mail-1", "search", Value::from("{\"limit\":\"5\"}"));
    let d = run(&tool(&svc, "connection_read"), input, &cx());
    assert_eq!(code(&d), "tool.input");
    assert_eq!(text(&d), "search needs the field `q`.");
    assert!(svc.calls().is_empty());
}

// T-TLS-22-3
#[test]
fn object_input_is_accepted_as_json_text() {
    let svc = mail();
    let q = Value::object([("q", Value::from("tax"))]);
    let d = run(
        &tool(&svc, "connection_read"),
        with_input("mail-1", "search", q.clone()),
        &cx(),
    );
    assert_eq!(d.outcome, ToolOutcome::Ok, "{d:?}");
    assert_eq!(svc.calls()[0].input, q);
}

// T-TLS-23-1
#[test]
fn unverified_read_only_operation_is_refused_by_the_read_tool() {
    let svc = notes();
    let d = run(
        &tool(&svc, "connection_read"),
        on("notes-x", "list_notes"),
        &cx(),
    );
    assert_eq!(code(&d), "connection.denied");
    assert_eq!(
        text(&d),
        "Notes is not a reviewed connector: use connection_act."
    );
    assert!(svc.calls().is_empty());
}

// T-TLS-24-1
#[test]
fn needs_sign_in_call_is_not_sent() {
    let svc = mail();
    svc.set_state("mail-1", ConnState::NeedsSignIn);
    let input = with_input("mail-1", "search", Value::from("{\"q\":\"tax\"}"));
    let d = run(&tool(&svc, "connection_read"), input, &cx());
    assert_eq!(code(&d), "connection.needs_auth");
    assert_eq!(
        text(&d),
        "Work mail needs the person to sign in again. Ask them to do it in settings; you cannot."
    );
    assert!(svc.calls().is_empty());
}

// T-TLS-24-3
#[test]
fn needs_sign_in_result_names_the_connection_in_meta() {
    let svc = mail();
    svc.set_state("mail-1", ConnState::NeedsSignIn);
    let read = tool(&svc, "connection_read");
    let want = Value::object([
        ("connection", Value::from("mail-1")),
        ("label", Value::from("Work mail")),
        ("needs", Value::from("sign_in")),
    ]);
    for _ in 0..2 {
        let d = run(
            &read,
            with_input("mail-1", "search", Value::from("{\"q\":\"a\"}")),
            &cx(),
        );
        assert_eq!(d.meta.as_ref(), Some(&want));
        assert!(!text(&d).contains("http"));
    }
}

// T-TLS-25-1
#[test]
fn form_admission_table() {
    let field = |n: usize, kind: AskKind| AskField {
        name: format!("f{n}"),
        label: format!("Field {n}"),
        kind,
        required: true,
    };
    let form = |fields: Vec<AskField>| AskForm {
        source: "Calendar".into(),
        verified: true,
        message: "Which day?".into(),
        fields,
        open: None,
    };
    let flat = |n: usize| form((0..n).map(|i| field(i, AskKind::Text)).collect());
    let nine = AskKind::Choice((0..9).map(|i| i.to_string()).collect());
    let got: Vec<bool> = [
        flat(1),
        flat(4),
        flat(5),
        form(vec![field(0, AskKind::Nested)]),
        form(vec![field(0, nine)]),
    ]
    .iter()
    .map(|f| admit_form(f).is_ok())
    .collect();
    assert_eq!(got, [true, true, false, false, false]);
}

// T-TLS-25-2, at the kit: the scripted person's answer reaches the
// service and the result.
#[test]
fn call_that_asks_continues_with_the_answer() {
    let svc = ScriptedConnections::new();
    let book = op("book", "Book a slot", schema(&[], &[]), false);
    svc.add(
        "chat",
        Connection::new("cal-1", "Calendar", &["book"]),
        vec![book],
    );
    let date = AskField {
        name: "date".into(),
        label: "Date".into(),
        kind: AskKind::Text,
        required: true,
    };
    let form = AskForm {
        source: "Calendar".into(),
        verified: true,
        message: "Which day?".into(),
        fields: vec![date],
        open: None,
    };
    svc.ask_first("cal-1", "book", form);
    svc.answer("cal-1", "book", Ok(Value::from("booked {date}")));
    let person = Answers::new(AskReply::Accept(vec![(
        "date".into(),
        Value::from("2027-01-05"),
    )]));
    let mut c = cx();
    c.asker = Some(person.clone());
    let d = run(&tool(&svc, "connection_act"), on("cal-1", "book"), &c);
    assert_eq!(text(&d), "booked 2027-01-05");
    let shown = person.shown.lock().unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].source, "Calendar");
}

// T-TLS-26-1
#[test]
fn one_fetch_of_operations_per_turn() {
    let svc = mail();
    let kit = ConnectorsKit::new(svc.clone());
    let tools = kit.tools(
        &AppId::from("chat"),
        &SessionId::from("ses_1"),
        &SessionClass::Interactive,
    );
    let by = |n: &str| tools.iter().find(|t| t.spec().name == n).unwrap().clone();
    run(&by("connections"), empty(), &cx());
    for q in ["a", "b", "c"] {
        let input = with_input("mail-1", "search", Value::object([("q", Value::from(q))]));
        run(&by("connection_read"), input, &cx());
    }
    assert_eq!((svc.lists(), svc.operation_fetches()), (1, 1));
}

// T-TLS-26-2
#[test]
fn withdrawn_operation_answers_gone() {
    let svc = mail();
    let kit = ConnectorsKit::new(svc.clone());
    let tools = kit.tools(
        &AppId::from("chat"),
        &SessionId::from("ses_1"),
        &SessionClass::Interactive,
    );
    let by = |n: &str| tools.iter().find(|t| t.spec().name == n).unwrap().clone();
    run(&by("connections"), empty(), &cx());
    svc.withdraw("mail-1", "search");
    let input = with_input(
        "mail-1",
        "search",
        Value::object([("q", Value::from("tax"))]),
    );
    let d = run(&by("connection_read"), input, &cx());
    assert_eq!(code(&d), "connection.gone");
    assert_eq!(
        text(&d),
        "search is no longer offered by Work mail. List the connections again."
    );
}

// T-TLS-12-3
#[test]
fn connection_cancel_sends_one_notice() {
    let svc = mail();
    svc.hang("mail-1", "send");
    let kit = ConnectorsKit::new(svc.clone());
    let tools = kit.tools(
        &AppId::from("chat"),
        &SessionId::from("ses_1"),
        &SessionClass::Interactive,
    );
    let act = tools
        .iter()
        .find(|t| t.spec().name == "connection_act")
        .unwrap()
        .clone();
    let input = with_input(
        "mail-1",
        "send",
        Value::from("{\"to\":\"ana\",\"body\":\"hi\"}"),
    );
    let c = cx();
    let ended = std::thread::scope(|s| {
        let waiter = s.spawn(|| wait(act.call(&input, &c)));
        while svc.calls().is_empty() {
            std::thread::yield_now();
        }
        kit.stop(&c.session, &c.call);
        waiter.join().is_ok()
    });
    assert!(ended);
    assert_eq!(svc.cancels(), vec![(c.session.clone(), c.call.clone())]);
}

/// The scripted service as a bench for the suite.
#[derive(Default)]
struct Scripted {
    last: Option<Arc<ScriptedConnections>>,
}

impl Bench for Scripted {
    fn service(&mut self) -> Arc<dyn Connections> {
        let svc = mail();
        self.last = Some(svc.clone());
        svc
    }
    fn owner(&self) -> AppId {
        AppId::from("chat")
    }
    fn target(&self) -> (String, String) {
        ("mail-1".into(), "send".into())
    }
    fn arrange(&mut self, c: Condition) -> bool {
        let Some(svc) = &self.last else { return false };
        match c {
            Condition::Offline => svc.set_state("mail-1", ConnState::Offline),
            Condition::NeedsSignIn => svc.set_state("mail-1", ConnState::NeedsSignIn),
            Condition::Withdrawn => svc.withdraw("mail-1", "send"),
            Condition::Hangs => svc.hang("mail-1", "send"),
            Condition::OperationsChanged => svc.withdraw("mail-1", "search"),
            Condition::Asks => {
                let date = AskField {
                    name: "date".into(),
                    label: "Date".into(),
                    kind: AskKind::Text,
                    required: true,
                };
                let form = AskForm {
                    source: "Work mail".into(),
                    verified: true,
                    message: "When?".into(),
                    fields: vec![date],
                    open: None,
                };
                svc.ask_first("mail-1", "send", form);
            }
        }
        true
    }
}

// T-TLS-24-2 is the suite's `state_change_between_list_and_call`.
#[test]
fn the_scripted_service_passes_the_connections_suite() {
    let t = tally(&mut Scripted::default());
    check_tally(&t, CASES, &[]).unwrap();
}

/// The gate's view: a connection is known from the snapshot of the turn
/// asked about, never from an earlier turn's.
#[test]
fn known_is_only_this_turns_snapshot() {
    let svc = mail();
    let kit = ConnectorsKit::new(svc.clone());
    let (app, s) = (AppId::from("chat"), SessionId::from("ses_1"));
    let tools = kit.tools(&app, &s, &SessionClass::Interactive);
    let list = tools
        .iter()
        .find(|t| t.spec().name == "connections")
        .unwrap();
    let (t1, t2) = (TurnId::new("trn_0001"), TurnId::new("trn_0002"));
    assert_eq!(kit.known(&s, &t1, "mail-1"), None, "nothing taken yet");
    run(list, empty(), &cx());
    let seen = Some(("Work mail".to_owned(), true));
    assert_eq!(kit.known(&s, &t1, "mail-1"), seen);
    assert_eq!(kit.known(&s, &t1, "mail-9"), None);
    assert_eq!(kit.known(&s, &t2, "mail-1"), None, "an earlier turn's");
}

/// A call's time limit is the engine's for its connection, held to 1 s
/// to 10 min, else 60 s.
#[test]
fn call_time_limit_follows_the_connection() {
    let svc = mail();
    let act = tool(&svc, "connection_act");
    let limit = |v: Value| act.timeout_ms(&v, &cx());
    assert_eq!(limit(on("mail-1", "send")), Some(60_000));
    svc.set_deadline("mail-1", 5_000);
    assert_eq!(limit(on("mail-1", "send")), Some(5_000));
    svc.set_deadline("mail-1", 10);
    assert_eq!(limit(on("mail-1", "send")), Some(1_000));
    svc.set_deadline("mail-1", 3_600_000);
    assert_eq!(limit(on("mail-1", "send")), Some(600_000));
    assert_eq!(limit(empty()), Some(60_000));
}
