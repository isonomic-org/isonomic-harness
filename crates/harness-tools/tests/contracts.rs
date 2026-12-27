// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tool, kit and result store suites on their fakes, and the canaries
//! that show each suite fails what it should.

use harness_core::contract::{check_tally, wait};
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::contract::*;
use harness_tools::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Returns its input as JSON.
struct Echo;
impl Tool for Echo {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "echo".into(),
            description: "Give back the input.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Engine,
            effects: Vec::new(),
            concurrency: Concurrency::Parallel,
            scope: None,
        }
    }
    fn call<'a>(&'a self, input: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        ready(ToolOutput::Done(ToolDone::json(input.clone())))
    }
}

/// Panics on purpose.
struct Panics;
impl Tool for Panics {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "panics".into(),
            ..Echo.spec()
        }
    }
    fn call<'a>(&'a self, _: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        panic!("on purpose")
    }
}

fn cx() -> ToolCtx {
    ToolCtx {
        session: SessionId::new("s1"),
        app: AppId::new("one"),
        call: CallId::new("c1"),
        now: 0,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
    }
}

// T-TLS-01-2
#[test]
fn tool_contract_call_never_panics_on_any_json() {
    let n = |u: u64| Value::Number(Number::Unsigned(u));
    let nested = Value::object([("b", Value::Array(vec![n(1), n(2)]))]);
    let inputs = vec![
        Value::Null,
        Value::Array(Vec::new()),
        Value::from("x"),
        n(3),
        Value::object(Vec::<(&str, Value)>::new()),
        Value::object([("a", nested)]),
    ];
    let tally = tool_tally(&Echo, &cx(), &inputs);
    assert_eq!(check_tally(&tally, CASES_TOOL, &[]), Ok(()));
    for input in &inputs {
        let ToolOutput::Done(done) = wait(call_caught(&Panics, input, &cx())) else {
            panic!("an ask")
        };
        assert_eq!(done.outcome, ToolOutcome::Error);
        assert_eq!(done.error.unwrap().code, "tool.panic");
    }
}

#[test]
fn tool_suite_fails_a_tool_that_panics() {
    let run = catch_unwind(AssertUnwindSafe(|| tool_tally(&Panics, &cx(), &[])));
    let err = run.unwrap_err();
    let text = err.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(text.starts_with("call_does_not_unwind"), "{text}");
}

#[test]
fn probe_kit_passes_the_kit_suite() {
    let tally = kit_tally(&ProbeBench(ProbeKit::new("probe")));
    assert_eq!(check_tally(&tally, CASES_KIT, &[]), Ok(()));
}

// T-TLS-02-2
#[test]
fn kit_contract_forget_leaves_nothing() {
    let kit = ProbeKit::new("probe");
    let s = SessionId::new("s1");
    kit.open(&s, None, &[]);
    kit.start(&s, &CallId::new("c1"));
    kit.start(&s, &CallId::new("c2"));
    assert_eq!(kit.kept(&s), 2);
    assert_eq!(wait(kit.forget(std::slice::from_ref(&s))), Ok(()));
    assert_eq!(kit.kept(&s), 0);
    assert_eq!(wait(kit.forget(std::slice::from_ref(&s))), Ok(()));
}

// T-TLS-12-2
#[test]
fn kit_stop_ends_the_calls_work() {
    let kit = ProbeKit::new("probe");
    let (s, c) = (SessionId::new("s1"), CallId::new("c1"));
    kit.start(&s, &c);
    assert_eq!(kit.running(&s, &c), 1);
    kit.stop(&s, &c);
    assert_eq!(kit.running(&s, &c), 0);
    kit.stop(&s, &c);
    assert_eq!(kit.running(&s, &c), 0);
}

#[test]
fn memory_results_pass_the_store_suite() {
    use harness_tools::results::contract;
    let tally = contract::tally(MemoryResults::with_limits, true);
    assert_eq!(check_tally(&tally, contract::CASES, &[]), Ok(()));
}

// T-TLS-15-1
#[test]
fn result_store_contract_limits_and_isolation() {
    let st = MemoryResults::new();
    let (s1, s2) = (SessionId::new("s1"), SessionId::new("s2"));
    let mib = "x".repeat(1024 * 1024);
    let c = |n: usize| CallId::new(format!("c{n}"));
    for n in 1..=65 {
        assert_eq!(wait(st.put(&s1, &c(n), &mib)), Ok(mib.len()));
    }
    assert_eq!(wait(st.read(&s1, &c(1))), Err(KeptError::Gone));
    for n in 2..=65 {
        assert!(wait(st.read(&s1, &c(n))).is_ok(), "c{n}");
    }
    let before = st.reads().len();
    assert_eq!(wait(st.read(&s2, &c(2))), Err(KeptError::Unknown));
    assert_eq!(st.reads().len(), before, "nothing of s1 was read");
    wait(st.forget(std::slice::from_ref(&s1)));
    for n in 1..=65 {
        assert_eq!(wait(st.read(&s1, &c(n))), Err(KeptError::Unknown));
    }
}
