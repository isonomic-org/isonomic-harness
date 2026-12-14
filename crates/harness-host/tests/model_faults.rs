// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Model faults by name: what each one does to a turn and what the log
//! keeps of it, and the seeded mix the soak test draws from.

use harness_core::*;
use harness_host::*;

/// A session on the test preset, with `faults` and then `after` queued as
/// the replies of its first turn, sent "hi", and the clock moved on past
/// the waits of its retries.
fn turn(faults: &[ModelFault], after: &[&str]) -> (MemoryHost, SessionId) {
    let (m, s) = turn_now(faults, after);
    // Retries wait 500 ms, then 1,000 ms.
    for _ in 0..3 {
        m.advance(1_000);
    }
    (m, s)
}

/// As `turn`, with the clock left where the turn began.
fn turn_now(faults: &[ModelFault], after: &[&str]) -> (MemoryHost, SessionId) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let opts = CreateOptions::default();
    let s = m
        .block_on(m.host.create_session(&a, &PresetId::from("test"), opts))
        .unwrap();
    for f in faults {
        m.model.fault(f.clone());
    }
    for t in after {
        m.model.text(t);
    }
    let input = Input {
        content: vec![Block::text("hi")],
        client_ref: None,
        user_action: None,
    };
    m.block_on(m.host.send(&a, &s, input)).unwrap();
    (m, s)
}

fn attempts(m: &MemoryHost, s: &SessionId) -> Vec<Attempt> {
    let log = m.log(s);
    let all = log.iter().filter_map(|e| match &e.event {
        Event::Attempt(t) => Some(t.clone()),
        _ => None,
    });
    all.collect()
}

/// The assistant events of reply steps (the title step's are left out).
fn assistants(m: &MemoryHost, s: &SessionId) -> Vec<Assistant> {
    let log = m.log(s);
    let replies: Vec<&StepId> = log
        .iter()
        .filter_map(|e| match &e.event {
            Event::StepStart(st) if st.purpose == Purpose::Reply => e.step.as_ref(),
            _ => None,
        })
        .collect();
    let all = log.iter().filter_map(|e| match &e.event {
        Event::Assistant(t) if e.step.as_ref().is_some_and(|s| replies.contains(&s)) => {
            Some(t.clone())
        }
        _ => None,
    });
    all.collect()
}

fn text(blocks: &[Block]) -> String {
    let parts = blocks.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    parts.collect()
}

fn turn_end(m: &MemoryHost, s: &SessionId) -> Option<TurnEnd> {
    m.log(s).iter().rev().find_map(|e| match &e.event {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    })
}

/// One attempt with this code, retried, then the reply "whole".
fn retried_once(m: &MemoryHost, s: &SessionId, code: &str) -> Attempt {
    let tries = attempts(m, s);
    assert_eq!(tries.len(), 1, "{tries:?}");
    let t = tries[0].clone();
    let error = t.error.clone().unwrap();
    assert_eq!(error.code, code);
    assert!(error.transient, "{error:?}");
    assert_eq!((t.retry, t.will_retry), (0, true));
    let said: Vec<String> = assistants(m, s).iter().map(|a| text(&a.content)).collect();
    assert_eq!(said, ["whole"]);
    assert_eq!(turn_end(m, s).unwrap().stop, TurnStop::Done);
    t
}

// T-EVL-02-1
#[test]
fn fault_disconnect_after_partial_keeps_no_text() {
    let half = ModelFault::DisconnectAfterPartial("half".into());
    let (m, s) = turn(&[half], &["whole"]);
    let said: Vec<String> = assistants(&m, &s)
        .iter()
        .map(|a| text(&a.content))
        .collect();
    assert_eq!(said, ["whole"]);
    let tries = attempts(&m, &s);
    assert_eq!(tries.len(), 1);
    assert_eq!(tries[0].error.as_ref().unwrap().code, "model.stream_closed");
    assert!(!said.iter().any(|t| t.contains("half")));
}

/// Every fault kind's name, in the order of the mix's table.
const NAMES: [&str; 11] = [
    "slow",
    "partial",
    "reset",
    "no_done",
    "empty",
    "rate_limit",
    "server_error",
    "stall",
    "max_tokens",
    "overflow",
    "malformed",
];

fn names(mix: &[MixEntry]) -> Vec<&'static str> {
    mix.iter()
        .map(|e| e.as_ref().map_or("plain", ModelFault::name))
        .collect()
}

// T-EVL-02-2
#[test]
fn fault_mix_is_deterministic() {
    assert_eq!(mix(7, 500), mix(7, 500));
    assert_ne!(mix(7, 500), mix(8, 500));
    let seven = names(&mix(7, 500));
    for name in NAMES {
        assert!(seven.contains(&name), "{name} is in the mix");
    }
    let malformed = seven.iter().filter(|n| **n == "malformed").count();
    assert_eq!(malformed, 7);
    let first = names(&mix(7, 8));
    let plain = ["plain"; 5];
    assert_eq!(first[..3], ["slow", "max_tokens", "server_error"]);
    assert_eq!(first[3..], plain);
    // The generator: the high half of each new state.
    let mut lcg = Lcg(0);
    assert_eq!(lcg.next(), (1442695040888963407u64 >> 32) as u32);
    assert!((0..1000).all(|_| lcg.below(7) < 7));
}

#[test]
fn fault_reset_is_logged_as_expected() {
    let (m, s) = turn(&[ModelFault::ResetBeforeFirst], &["whole"]);
    let t = retried_once(&m, &s, "model.unreachable");
    let error = t.error.unwrap();
    assert_eq!(error.message, "The model server could not be reached.");
    assert!(t.content.is_empty());
}

#[test]
fn fault_partial_is_logged_as_expected() {
    let half = ModelFault::DisconnectAfterPartial("half".into());
    let (m, s) = turn(&[half], &["whole"]);
    let t = retried_once(&m, &s, "model.stream_closed");
    assert_eq!(t.error.unwrap().message, "The model stream closed early.");
    // The partial text stays in the attempt, for display only.
    assert_eq!(text(&t.content), "half");
}

#[test]
fn fault_no_done_is_logged_as_expected() {
    let half = ModelFault::EndWithoutDone("half".into());
    let (m, s) = turn(&[half], &["whole"]);
    let t = retried_once(&m, &s, "model.ended");
    assert_eq!(text(&t.content), "half");
}

#[test]
fn fault_empty_is_logged_as_expected() {
    let (m, s) = turn(&[ModelFault::Empty], &["whole"]);
    // An empty reply is asked for again once, at once.
    let tries = attempts(&m, &s);
    assert_eq!(tries.len(), 1, "{tries:?}");
    let error = tries[0].error.clone().unwrap();
    assert_eq!(error.code, runtime::errors::MODEL_EMPTY);
    assert!(tries[0].will_retry);
    let said: Vec<String> = assistants(&m, &s)
        .iter()
        .map(|a| text(&a.content))
        .collect();
    assert_eq!(said, ["whole"]);
    assert_eq!(turn_end(&m, &s).unwrap().stop, TurnStop::Done);
    // Twice empty: written as it is, and the turn has no answer.
    let (m, s) = turn(&[ModelFault::Empty, ModelFault::Empty], &[]);
    let said = assistants(&m, &s);
    assert_eq!(said.len(), 1);
    assert!(said[0].content.is_empty(), "{said:?}");
    assert_eq!(said[0].stop, StopReason::End);
    let end = turn_end(&m, &s).unwrap();
    assert_eq!(end.stop, TurnStop::Done);
    assert_eq!(end.reason.as_deref(), Some(runtime::NO_ANSWER));
}

#[test]
fn fault_stall_is_logged_as_expected() {
    let (m, s) = turn(&[ModelFault::Stall], &["whole"]);
    assert!(turn_end(&m, &s).is_none());
    // The test preset's hang time is ten seconds.
    m.advance(10_001);
    // The retry waits for its time.
    m.advance(500);
    retried_once(&m, &s, "model.timeout");
}

#[test]
fn fault_malformed_is_logged_as_expected() {
    let raw = "{\"zone\": ";
    let bad = ModelFault::Malformed {
        tool: "now".into(),
        raw: raw.into(),
    };
    let (m, s) = turn(&[bad], &["It is 09:00."]);
    let log = m.log(&s);
    let call = log.iter().find_map(|e| match &e.event {
        Event::ToolCall(c) => Some(c.clone()),
        _ => None,
    });
    let call = call.unwrap();
    assert_eq!(call.tool, "now");
    assert_eq!(call.input_raw.as_deref(), Some(raw));
    let result = log.iter().find_map(|e| match &e.event {
        Event::ToolResult(r) if r.call == call.call => Some(r.clone()),
        _ => None,
    });
    assert_eq!(result.unwrap().outcome, ToolOutcome::Error);
    let said = assistants(&m, &s);
    assert_eq!(said.len(), 2);
    assert_eq!(said[0].stop, StopReason::ToolUse);
    assert_eq!(text(&said[1].content), "It is 09:00.");
    assert_eq!(turn_end(&m, &s).unwrap().stop, TurnStop::Done);
}

#[test]
fn fault_rate_limit_is_logged_as_expected() {
    let (m, s) = turn(&[ModelFault::RateLimit(2000)], &["whole"]);
    let t = retried_once(&m, &s, "model.rate_limited");
    let message = t.error.unwrap().message;
    assert_eq!(message, "The model server is busy. Retry after 2000 ms.");
}

#[test]
fn fault_server_error_is_logged_as_expected() {
    let three = vec![ModelFault::ServerError; 3];
    let (m, s) = turn(&three, &[]);
    let tries = attempts(&m, &s);
    let retries: Vec<(u32, bool)> = tries.iter().map(|t| (t.retry, t.will_retry)).collect();
    assert_eq!(retries, [(0, true), (1, true), (2, false)]);
    for t in &tries {
        let error = t.error.as_ref().unwrap();
        assert_eq!(error.code, "model.server_error");
        assert_eq!(error.message, "The model server failed.");
    }
    assert!(assistants(&m, &s).is_empty());
    let end = turn_end(&m, &s).unwrap();
    assert_eq!(end.stop, TurnStop::Failed);
    assert_eq!(end.error.unwrap().code, "model.server_error");
}

#[test]
fn fault_overflow_is_logged_as_expected() {
    let (m, s) = turn(&[ModelFault::Overflow], &["unused"]);
    let tries = attempts(&m, &s);
    assert_eq!(tries.len(), 1, "{tries:?}");
    let error = tries[0].error.clone().unwrap();
    assert_eq!(error.code, "context.overflow");
    assert!(!error.transient);
    // The loop makes room and asks again, but a first message leaves
    // nothing older to make room with: the turn fails without a request.
    assert!(tries[0].will_retry);
    let end = turn_end(&m, &s).unwrap();
    assert_eq!(end.stop, TurnStop::Failed);
    assert_eq!(end.error.unwrap().code, "context.too_large");
}

#[test]
fn fault_max_tokens_is_logged_as_expected() {
    let (m, s) = turn(&[ModelFault::MaxTokens("cut".into())], &[]);
    assert!(attempts(&m, &s).is_empty());
    let said = assistants(&m, &s);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(text(&said[0].content), "cut");
    assert_eq!(said[0].stop, StopReason::MaxTokens);
    assert_eq!(turn_end(&m, &s).unwrap().stop, TurnStop::Done);
}

#[test]
fn fault_slow_is_logged_as_expected() {
    let slow = ModelFault::Slow {
        ms: 1000,
        text: "slow".into(),
    };
    let (m, s) = turn_now(&[slow], &[]);
    assert!(turn_end(&m, &s).is_none());
    m.advance(999);
    assert!(turn_end(&m, &s).is_none());
    m.advance(1);
    assert!(attempts(&m, &s).is_empty());
    let said: Vec<String> = assistants(&m, &s)
        .iter()
        .map(|a| text(&a.content))
        .collect();
    assert_eq!(said, ["slow"]);
    assert_eq!(turn_end(&m, &s).unwrap().stop, TurnStop::Done);
}

#[test]
fn every_fault_has_its_name() {
    let all = [
        ModelFault::Slow {
            ms: 1,
            text: "t".into(),
        },
        ModelFault::DisconnectAfterPartial("t".into()),
        ModelFault::ResetBeforeFirst,
        ModelFault::EndWithoutDone("t".into()),
        ModelFault::Empty,
        ModelFault::RateLimit(1),
        ModelFault::ServerError,
        ModelFault::Stall,
        ModelFault::MaxTokens("t".into()),
        ModelFault::Overflow,
        ModelFault::Malformed {
            tool: "now".into(),
            raw: "{".into(),
        },
    ];
    let names: Vec<&str> = all.iter().map(ModelFault::name).collect();
    assert_eq!(names, NAMES);
}
