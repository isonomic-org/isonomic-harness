// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted model: replies by lane, strict mode, the record of every
//! request with its lane, and the request check it runs on each request.

use harness_core::contract::wait;
use harness_core::future::{next, BoxStream};
use harness_core::*;
use harness_host::scripted::{BAD_REQUEST, REPLY, SCRIPT_EXHAUSTED, SUMMARY};
use harness_host::*;
use harness_log::history::SUMMARY_PROMPT;
use harness_log::*;
use std::collections::BTreeMap;

type Item = Result<ModelEvent, ErrorInfo>;

fn request(system: &str) -> ModelRequest {
    ModelRequest {
        model: "test:scripted".into(),
        params: Params {
            max_output_tokens: 256,
            reasoning: Reasoning::Off,
            options: BTreeMap::new(),
        },
        system: system.into(),
        messages: vec![Message {
            role: Role::User,
            content: vec![Part::Text { text: "Hi.".into() }],
        }],
        tools: Vec::new(),
        prefill: false,
        privacy: Vec::new(),
        redacted: Vec::new(),
        as_of: 0,
        hints: Default::default(),
    }
}

/// Every item of a stream that ends.
fn drain(mut s: BoxStream<'static, Item>) -> Vec<Item> {
    let mut out = Vec::new();
    while let Some(item) = wait(Box::pin(next(&mut s))) {
        out.push(item);
    }
    out
}

fn texts(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|i| match i {
            Ok(ModelEvent::Text(t)) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

fn ask(model: &ScriptedModel, system: &str) -> Vec<Item> {
    drain(model.stream(request(system), CancelToken::new()))
}

/// The test preset under another id with one line changed.
fn preset(id: &str, from: &str, to: &str) -> String {
    let (text, _) = harness_preset::builtin("test").unwrap();
    assert!(text.contains(from), "the test preset has {from}");
    text.replace("id = \"test\"", &format!("id = \"{id}\""))
        .replace(from, to)
}

fn session(m: &MemoryHost, toml: Option<String>) -> (Caller, SessionId) {
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let id = match toml {
        Some(t) => {
            m.block_on(m.host.put_preset(&a, t)).unwrap();
            "custom"
        }
        None => "test",
    };
    let opts = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(&a, &PresetId::from(id), opts))
        .unwrap();
    (a, s)
}

fn send(m: &MemoryHost, a: &Caller, s: &SessionId, text: &str) {
    let input = Input {
        content: vec![Block::text(text)],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(a, s, input)).unwrap();
}

fn turn_end(m: &MemoryHost, s: &SessionId) -> TurnEnd {
    m.log(s)
        .iter()
        .rev()
        .find_map(|e| match &e.event {
            Event::TurnEnd(t) => Some(t.clone()),
            _ => None,
        })
        .expect("the turn ended")
}

#[test]
fn scripted_model_strict_exhaustion_is_an_error() {
    let model = ScriptedModel::default();
    model.strict();
    model.text("a");
    model.text("b");
    assert_eq!(texts(&ask(&model, "You help.")), ["a"]);
    assert_eq!(texts(&ask(&model, "You help.")), ["b"]);
    let third = ask(&model, "You help.");
    assert_eq!(third.len(), 1, "{third:?}");
    let Err(e) = &third[0] else {
        panic!("an error: {third:?}")
    };
    assert_eq!(e.code, SCRIPT_EXHAUSTED);
    assert_eq!(e.message, "No scripted reply is left on lane reply.");
    assert!(!e.transient);
}

#[test]
fn scripted_model_routes_by_lane() {
    let model = ScriptedModel::default();
    model.text_on(REPLY, "t1");
    model.text_on(REPLY, "t2");
    model.text_on(SUMMARY, "s1");
    assert_eq!(texts(&ask(&model, "You help.")), ["t1"]);
    assert_eq!(texts(&ask(&model, SUMMARY_PROMPT)), ["s1"]);
    assert_eq!(texts(&ask(&model, "You help.")), ["t2"]);
    assert_eq!(model.lanes(), ["reply", "summary", "reply"]);
    assert_eq!(model.seen()[1].request.system, SUMMARY_PROMPT);
}

// A summary request is the conversation with the instruction as
// its last user message, and still takes the summary lane.
#[test]
fn summary_shaped_request_takes_the_summary_lane() {
    let model = ScriptedModel::default();
    model.text_on(REPLY, "t1");
    model.text_on(SUMMARY, "s1");
    let mut req = request("You help.");
    req.messages.push(harness_log::history::summary_ask());
    assert_eq!(texts(&drain(model.stream(req, CancelToken::new()))), ["s1"]);
    assert_eq!(texts(&ask(&model, "You help.")), ["t1"]);
    assert_eq!(model.lanes(), ["summary", "reply"]);
}

#[test]
fn an_added_lane_is_tried_first_and_an_unknown_lane_panics() {
    let model = ScriptedModel::default();
    model.lane(Lane {
        name: "notes",
        pick: |r| r.system.starts_with("Notes"),
    });
    model.text_on("notes", "n1");
    model.text("r1");
    assert_eq!(texts(&ask(&model, "Notes for later.")), ["n1"]);
    assert_eq!(texts(&ask(&model, "You help.")), ["r1"]);
    assert_eq!(model.lanes(), ["notes", "reply"]);
    let unknown = std::panic::catch_unwind(|| model.text_on("nowhere", "x"));
    let message = *unknown.unwrap_err().downcast::<String>().unwrap();
    assert_eq!(message, "no lane nowhere");
}

#[test]
fn scripted_model_finish_reports_unused() {
    let model = ScriptedModel::default();
    model.strict();
    assert_eq!(model.finish(), Ok(()));
    model.text_on(SUMMARY, "s");
    assert_eq!(model.finish(), Err("summary: 1 unused".to_owned()));
    model.text("a");
    model.text("b");
    let both = Err("reply: 2 unused, summary: 1 unused".to_owned());
    assert_eq!(model.finish(), both);
}

#[test]
fn strict_mode_holds_a_request_to_the_reported_context() {
    let model = ScriptedModel::default();
    model.strict();
    model.set_context(4);
    model.text("unused");
    let out = ask(&model, "You help.");
    let [Err(e)] = &out[..] else {
        panic!("one error: {out:?}")
    };
    assert_eq!(e.code, "context.overflow");
    assert_eq!(e.message, "The request is larger than the model's context.");
    // The reply is still there: the check consumed nothing.
    assert_eq!(model.finish(), Err("reply: 1 unused".to_owned()));
}

#[test]
fn a_hung_reply_is_sealed_by_the_hang_timer() {
    let m = MemoryHost::new();
    let toml = preset("custom", "hang_ms = 10000", "hang_ms = 30000");
    let (a, s) = session(&m, Some(toml));
    for _ in 0..2 {
        m.model.hang(vec![Ok(ModelEvent::Text("par".into()))]);
    }
    send(&m, &a, &s, "Hi.");
    // Each hang is found, then its retry waits for its time. A timed-out
    // request is tried again once only (#181).
    for _ in 0..2 {
        m.advance(30_001);
        m.advance(1_000);
    }
    let attempts: Vec<Attempt> = m
        .log(&s)
        .iter()
        .filter_map(|e| match &e.event {
            Event::Attempt(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(attempts.len(), 2, "{attempts:?}");
    for (i, t) in attempts.iter().enumerate() {
        assert_eq!(t.error.as_ref().unwrap().code, "model.timeout");
        assert_eq!(t.retry, i as u32);
        assert_eq!(t.will_retry, i < 1);
    }
    let end = turn_end(&m, &s);
    assert_eq!(end.stop, TurnStop::Failed);
    assert_eq!(end.error.unwrap().code, "model.timeout");
    let streams = m.model.lanes().iter().filter(|l| *l == REPLY).count();
    assert_eq!(streams, 2);
}

#[test]
fn every_sent_request_equals_the_rebuilt_one() {
    let m = MemoryHost::new();
    let (a, s) = session(&m, None);
    m.model.calls(&[("now", "{}")]);
    m.model.text("done");
    send(&m, &a, &s, "What time is it?");
    assert_eq!(turn_end(&m, &s).stop, TurnStop::Done);
    let log = m.log(&s);
    let steps: Vec<StepId> = log
        .iter()
        .filter_map(|e| match &e.event {
            Event::StepStart(st) if st.purpose == Purpose::Reply => e.step.clone(),
            _ => None,
        })
        .collect();
    let seen: Vec<Seen> = m.model.seen();
    let sent: Vec<&Seen> = seen.iter().filter(|x| x.lane == REPLY).collect();
    assert_eq!(steps.len(), 2);
    assert_eq!(sent.len(), 2);
    for (step, seen) in steps.iter().zip(sent) {
        let rebuilt = request_for(&log, step).unwrap();
        assert_eq!(seen.request.bytes(), rebuilt.bytes(), "step {step}");
    }
}

#[test]
fn a_bad_request_fails_the_turn_where_it_was_made() {
    let m = MemoryHost::new();
    // A preset with no persona text makes a request with no system text.
    let toml = preset("custom", "prompt = \"You are a test assistant.\"", "");
    let (a, s) = session(&m, Some(toml));
    m.model.text("never sent");
    send(&m, &a, &s, "Hi.");
    let end = turn_end(&m, &s);
    assert_eq!(end.stop, TurnStop::Failed);
    let error = end.error.unwrap();
    assert_eq!(error.code, BAD_REQUEST);
    assert_eq!(error.message, "empty system text");
    // The reply was not taken: the check runs before a reply is used.
    assert_eq!(m.model.finish(), Err("reply: 1 unused".to_owned()));

    // Unchecked, the same request is answered.
    let m = MemoryHost::new();
    m.model.unchecked();
    let toml = preset("custom", "prompt = \"You are a test assistant.\"", "");
    let (a, s) = session(&m, Some(toml));
    m.model.text("answered");
    send(&m, &a, &s, "Hi.");
    assert_eq!(turn_end(&m, &s).stop, TurnStop::Done);
}
