// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The to-do list and the plan (AGT-11, AGT-13).

use harness_core::future::BoxFuture;
use harness_core::lists;
use harness_core::*;
use harness_testkit::gen::Lcg;
use harness_toolkit::{PlanTool, Todo};
use harness_tools::{Tool, ToolCtx, ToolOutput};

fn poll<T>(f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut f = f;
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("the list tools are ready at once"),
    }
}

fn cx() -> ToolCtx {
    ToolCtx {
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
        session: SessionId::from("ses_a"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: 0,
        child: None,
    }
}

fn run(tool: &dyn Tool, input: &Value) -> (ToolOutcome, String, Option<String>) {
    match poll(tool.call(input, &cx())) {
        ToolOutput::Done(d) => {
            let text = d.content.iter().filter_map(|b| match b {
                Block::Text { text } => Some(text.as_str()),
                _ => None,
            });
            (d.outcome, text.collect(), d.error.map(|e| e.code))
        }
        ToolOutput::Ask(q) => panic!("unexpected question {q:?}"),
    }
}

fn todo(action: &str, item: Option<&str>) -> Value {
    let mut pairs = vec![("action", Value::from(action))];
    pairs.extend(item.map(|i| ("item", Value::from(i))));
    Value::object(pairs)
}

fn steps(steps: &[&str], current: Option<u64>) -> Value {
    let list = Value::Array(steps.iter().map(|s| Value::from(*s)).collect());
    let mut pairs = vec![("steps", list)];
    pairs.extend(current.map(|c| ("current", Value::from(c))));
    Value::object(pairs)
}

// T-AGT-11-1
#[test]
fn start_marks_one_item_underway() {
    let t = Todo::default();
    run(&t, &todo("add", Some("Read the brief")));
    run(&t, &todo("add", Some("Draft the outline")));
    run(&t, &todo("start", Some("1")));
    assert_eq!(run(&t, &todo("start", Some("2"))).1, "Started.");
    assert_eq!(
        run(&t, &todo("list", None)).1,
        "1. [ ] Read the brief\n2. [>] Draft the outline"
    );
}

// T-AGT-11-2
#[test]
fn list_is_capped_at_fifty_items() {
    let t = Todo::default();
    for i in 0..50 {
        assert_eq!(
            run(&t, &todo("add", Some(&format!("item {i}")))).1,
            "Added."
        );
    }
    let (outcome, text, code) = run(&t, &todo("add", Some("one more")));
    assert_eq!(outcome, ToolOutcome::Error);
    assert_eq!(code.as_deref(), Some("tool.input"));
    assert_eq!(text, "The list is full (50 items). Remove one first.");
    assert_eq!(run(&t, &todo("list", None)).1.lines().count(), 50);
}

fn event(seq: u64, event: Event) -> SessionEvent {
    SessionEvent {
        session: SessionId::from("ses_a"),
        seq,
        at: 0,
        turn: None,
        step: None,
        event,
    }
}

fn call(id: &str, tool: &str, input: Value) -> Event {
    Event::ToolCall(ToolCall {
        call: CallId::from(id),
        tool: tool.into(),
        kind: ToolKind::Engine,
        input,
        input_raw: None,
        effects: vec![],
        batch: None,
        child: None,
    })
}

fn result(id: &str, outcome: ToolOutcome) -> Event {
    Event::ToolResult(ToolResult {
        meta: None,
        call: CallId::from(id),
        outcome,
        content: vec![],
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
    })
}

// T-AGT-11-3
#[test]
fn replay_equals_live_state() {
    let actions = [
        "add", "start", "done", "check", "undo", "remove", "list", "jump",
    ];
    for seed in 0..60u64 {
        let mut rng = Lcg(seed);
        let live = Todo::default();
        let mut log = Vec::new();
        for n in 0..rng.below(41) {
            let action = actions[rng.below(actions.len() as u32) as usize];
            let item = match rng.below(3) {
                0 => format!("{}", rng.below(6) + 1),
                1 => format!("task {}", rng.below(4)),
                _ => String::new(),
            };
            let input = todo(action, (!item.is_empty()).then_some(item.as_str()));
            let id = format!("cal_{n:04}");
            let (outcome, _, _) = run(&live, &input);
            log.push(event(2 * n as u64, call(&id, "todo", input)));
            log.push(event(2 * n as u64 + 1, result(&id, outcome)));
        }
        let replayed = Todo::default();
        replayed.replay(&SessionId::from("ses_a"), &log);
        let session = SessionId::from("ses_a");
        let text = live.render(&session);
        assert_eq!(replayed.render(&session), text, "seed {seed}");
        assert_eq!(lists::render_todo(&lists::todo_state(&log)), text);
        assert!(text.lines().filter(|l| l.contains("[>]")).count() <= 1);
    }
}

// T-AGT-13-1
#[test]
fn plan_caps_steps_at_twenty() {
    let p = PlanTool::default();
    let many: Vec<String> = (1..=21).map(|i| format!("s{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let (outcome, text, code) = run(&p, &steps(&many, None));
    assert_eq!(
        (outcome, code.as_deref()),
        (ToolOutcome::Error, Some("tool.input"))
    );
    assert_eq!(text, "A plan holds at most 20 steps.");
    assert_eq!(p.render(&SessionId::from("ses_a")), None);
}

// T-AGT-13-2
#[test]
fn plan_current_must_be_in_range() {
    let p = PlanTool::default();
    let plan = ["Read", "Write", "Check"];
    let (outcome, text, _) = run(&p, &steps(&plan, Some(4)));
    assert_eq!(outcome, ToolOutcome::Error);
    assert_eq!(text, "`current` must be between 1 and 3.");
    assert_eq!(run(&p, &steps(&plan, Some(2))).1, "Plan recorded: 3 steps.");
    assert_eq!(
        p.render(&SessionId::from("ses_a")).unwrap(),
        "  1. Read\n→ 2. Write\n  3. Check"
    );
}

#[test]
fn the_list_errors_read_as_the_docs_say() {
    let t = Todo::default();
    assert_eq!(
        run(&t, &todo("add", None)).1,
        "todo needs an `item` for add."
    );
    assert_eq!(
        run(&t, &todo("done", Some("3"))).1,
        "No item \"3\" on the list."
    );
    let long = "x".repeat(201);
    assert_eq!(
        run(&t, &todo("add", Some(&long))).1,
        "An item is at most 200 characters."
    );
    assert_eq!(
        run(&t, &todo("x", None)).1,
        "Unknown todo action \"x\"; use add, start, done, undo, remove or list."
    );
    assert_eq!(run(&t, &todo("list", None)).1, "The list is empty.");
    let p = PlanTool::default();
    assert_eq!(run(&p, &steps(&[" "], None)).1, "plan needs `steps`.");
    assert_eq!(
        run(&p, &steps(&[&long], None)).1,
        "A step is at most 200 characters."
    );
}
