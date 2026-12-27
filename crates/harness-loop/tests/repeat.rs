// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Repeated calls: the third identical call with the same result gets a
//! note, the fifth ends the turn, and the record the loop keeps is the
//! one the log gives.

mod common;
use common::*;
use harness_core::components::Components;
use harness_core::*;
use harness_loop::repeat::{result_digest, signature, Record, Repeat};
use harness_loop::{Config, Input};

const READ: &str = r#"{"path":"a.txt"}"#;

fn kit() -> Vec<ToolSpec> {
    let tool = |name: &str| spec(name, ToolKind::Engine, &[], Concurrency::Serial);
    vec![tool("read_file"), tool("process_read"), tool("list_dir")]
}

/// One step that calls `tool` with `input`, answered with `text`.
fn round(d: &mut Driver, tool: &str, input: &str, text: &str) {
    d.call_tools(&[(tool, input)]);
    let call = d.runs.last().expect("the call ran").0.call.clone();
    d.tool_ok(&call, text);
}

fn results(d: &Driver) -> Vec<ToolResult> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    all.collect()
}

fn noted(r: &ToolResult) -> bool {
    let text = r.content.iter().find_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    text.is_some_and(|t| t.ends_with(&format!("\n{}", runtime::REPEAT_NOTE)))
}

fn turn_end(d: &Driver) -> Option<TurnEnd> {
    d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    })
}

fn turn(d: &Driver) -> TurnId {
    let id = d.own().into_iter().rev().find_map(|e| e.turn.clone());
    id.expect("a turn")
}

#[test]
fn third_identical_call_gets_note() {
    let mut d = Driver::new(kit());
    d.user("Read a.txt.");
    for _ in 0..3 {
        round(&mut d, "read_file", READ, "hello");
    }
    let r = results(&d);
    assert_eq!(
        r.iter().map(noted).collect::<Vec<_>>(),
        [false, false, true]
    );
    let want = format!("hello\n{}", runtime::REPEAT_NOTE);
    assert_eq!(r[2].content, vec![Block::text(want)]);
    assert!(d.s.running(), "the turn goes on");
    d.reply("It says hello.");
    d.check();
}

#[test]
fn fifth_identical_call_ends_turn() {
    let mut d = Driver::new(kit());
    d.user("Read a.txt.");
    for _ in 0..4 {
        round(&mut d, "read_file", READ, "hello");
    }
    let asked = d.requests.len();
    round(&mut d, "read_file", READ, "hello");
    assert_eq!(d.requests.len(), asked, "no further request");
    assert_eq!(results(&d).len(), 5, "the fifth result is written");
    let end = turn_end(&d).expect("the turn ended");
    assert_eq!(end.stop, TurnStop::Failed);
    let err = end.error.expect("an error");
    assert_eq!(err.code, runtime::errors::LOOP_REPEATED_CALLS);
    assert_eq!(err.message, runtime::REPEATED_CALLS);
    d.check();
}

#[test]
fn changing_results_do_not_count() {
    let mut d = Driver::new(kit());
    d.user("Watch p1.");
    let input = r#"{"process":"p1"}"#;
    for text in ["a", "b", "c", "d", "e"] {
        round(&mut d, "process_read", input, text);
    }
    assert!(!results(&d).iter().any(noted));
    assert!(d.s.running(), "the turn continues");
    assert_eq!(d.requests.len(), 6);
    d.reply("It printed a to e.");
    d.check();
}

/// A small seeded generator for test loops.
struct Lcg(u64);
impl Lcg {
    fn draw(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn below(&mut self, bound: u32) -> u32 {
        self.draw() % bound.max(1)
    }
}

#[test]
fn call_signature_ignores_key_order() {
    for seed in 1..=200u64 {
        let mut r = Lcg(seed);
        let n = 1 + r.below(8) as usize;
        let mut pairs: Vec<(String, Value)> = (0..n)
            .map(|i| {
                let v = match r.below(3) {
                    0 => Value::from(format!("v{}", r.below(100))),
                    1 => Value::from(r.below(1000) as u64),
                    _ => Value::object([("x", Value::from(i as u64))]),
                };
                (format!("k{i}"), v)
            })
            .collect();
        let a = Value::object(pairs.clone());
        for i in (1..n).rev() {
            pairs.swap(i, r.below(i as u32 + 1) as usize);
        }
        let b = Value::object(pairs);
        assert_eq!(signature("t", &a), signature("t", &b), "seed {seed}");
    }
    let one = Value::object([("a", Value::from(1u64)), ("b", Value::from(2u64))]);
    let two = Value::object([("b", Value::from(2u64)), ("a", Value::from(1u64))]);
    assert_eq!(signature("t", &one), signature("t", &two));
    assert_ne!(signature("t", &one), signature("u", &one));
}

#[test]
fn two_call_cycle_gets_note_on_sixth() {
    let mut d = Driver::new(kit());
    d.user("Read a.txt and list the folder.");
    for _ in 0..3 {
        round(&mut d, "read_file", READ, "hello");
        round(&mut d, "list_dir", "{}", "a.txt");
    }
    let marks: Vec<bool> = results(&d).iter().map(noted).collect();
    assert_eq!(marks, [false, false, false, false, false, true]);
    assert!(d.s.running());
    d.reply("Done.");
    d.check();
}

#[test]
fn equal_calls_of_one_step_count_once() {
    let mut d = Driver::new(kit());
    d.user("Read a.txt.");
    d.call_tools(&[("read_file", READ); 6]);
    for n in 0..6 {
        let call = d.runs[n].0.call.clone();
        d.tool_ok(&call, "hello");
    }
    assert!(!results(&d).iter().any(noted));
    round(&mut d, "read_file", READ, "hello");
    assert!(!results(&d).iter().any(noted));
    round(&mut d, "read_file", READ, "hello");
    assert!(results(&d).last().is_some_and(noted), "the third step");
    d.reply("Done.");
    d.check();
}

#[test]
fn record_from_log_matches_live() {
    let mut d = Driver::new(kit());
    d.user("Read around.");
    let script = [
        ("read_file", READ, "hello"),
        ("list_dir", "{}", "a.txt"),
        ("read_file", READ, "hello"),
        ("list_dir", "{}", "a.txt"),
        ("read_file", READ, "hello"),
        ("list_dir", "{}", "a.txt"),
        ("process_read", "{}", "x"),
    ];
    let mut live = Record::default();
    let mut verdicts = Vec::new();
    for (tool, input, text) in script {
        round(&mut d, tool, input, text);
        let input: Value = serde_json::from_str(input).unwrap();
        let digest = result_digest(&[Block::text(text)]);
        verdicts.push(live.push(signature(tool, &input), digest));
        live.next_step();
        assert_eq!(Record::from_log(d.s.events(), &turn(&d)), live);
    }
    let notes: Vec<bool> = results(&d).iter().map(noted).collect();
    let want: Vec<bool> = verdicts.iter().map(|v| *v == Repeat::Note).collect();
    assert_eq!(notes, want);
    assert!(!verdicts.contains(&Repeat::Stop));
    d.reply("Done.");
    d.check();
}

/// Results that hold only data count as different when the data differs.
#[test]
fn changing_data_results_do_not_count() {
    let mut d = Driver::new(kit());
    d.user("Watch p1.");
    for percent in [0i64, 20, 40, 60, 80] {
        d.call_tools(&[("process_read", r#"{"process":"p1"}"#)]);
        let call = d.runs.last().unwrap().0.call.clone();
        let value = Value::object([("percent", Value::from(percent))]);
        let mut done = harness_tools::ToolDone::ok("");
        done.content = vec![Block::Json { value }];
        let output = harness_tools::ToolOutput::Done(done);
        d.send(Input::Tool { call, output });
    }
    assert!(!results(&d).iter().any(noted));
    assert!(d.s.running(), "the turn continues");
}

/// The fifth identical call after four denials is not run, nor asked about:
/// the turn ends while another call of the step would wait, under its own
/// approval or under a batch. Each approval is decided once.
#[test]
fn a_repeat_stop_decides_each_approval_once() {
    for (batch, approvals) in [(false, 4), (true, 4)] {
        let conc = match batch {
            true => Concurrency::Serial,
            false => Concurrency::Parallel,
        };
        let send = spec("send", ToolKind::Engine, &[Effect::ActsOutward], conc);
        let set = Components {
            batch,
            ..Components::default()
        };
        let cfg = Config::new(preset("test"), None, vec![send]).with_components(Some(set));
        let mut d = Driver::with(cfg);
        d.user("Send it.");
        let (one, two) = (("send", r#"{"to":"a"}"#), ("send", r#"{"to":"b"}"#));
        for i in 0..5 {
            if i == 4 {
                d.user("Something else.");
                d.call_tools(&[one, two]);
            } else {
                d.call_tools(&[one]);
            }
            let Some(approval) = open_approvals(&d).first().cloned() else {
                assert_eq!(i, 4, "only the fifth is not asked about");
                continue;
            };
            d.send(Input::Decision(ApprovalDecision {
                remember: None,
                approval,
                decision: Decision::Deny,
                basis: Basis::User,
                by: Decider {
                    scope: DeciderScope::Shell,
                    app: None,
                },
                answer: None,
                reason: None,
            }));
        }
        let own = d.own();
        let decided = own.iter().filter_map(|e| match &e.event {
            Event::ApprovalDecision(x) => Some(x.approval.clone()),
            _ => None,
        });
        let mut decided: Vec<ApprovalId> = decided.collect();
        let all = decided.len();
        decided.dedup();
        assert_eq!((decided.len(), all), (approvals, approvals), "{batch}");
    }
}

fn open_approvals(d: &Driver) -> Vec<ApprovalId> {
    let mut open = Vec::new();
    for e in d.own() {
        match &e.event {
            Event::ApprovalRequest(r) => open.push(r.approval.clone()),
            Event::ApprovalDecision(x) => open.retain(|a| a != &x.approval),
            _ => {}
        }
    }
    open
}
