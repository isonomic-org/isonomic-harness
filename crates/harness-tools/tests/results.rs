// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `result_read`: parts and found lines of a kept result.

use harness_core::contract::wait;
use harness_core::*;
use harness_tools::*;
use std::sync::Arc;

fn cx(cap: usize) -> ToolCtx {
    ToolCtx {
        session: SessionId::new("s1"),
        app: AppId::new("one"),
        call: CallId::new("r1"),
        now: 0,
        child: None,
        result_cap: Some(cap),
        turn: None,
        asker: None,
        approved: false,
    }
}

fn read(store: Arc<MemoryResults>, input: Value, cap: usize) -> ToolDone {
    let tool = ResultRead::new(store);
    match wait(tool.call(&input, &cx(cap))) {
        ToolOutput::Done(d) => d,
        ToolOutput::Ask(_) => panic!("an ask"),
    }
}

fn text(d: &ToolDone) -> String {
    match &d.content[0] {
        Block::Text { text } => text.clone(),
        _ => panic!("not text"),
    }
}

fn input(pairs: Vec<(&str, Value)>) -> Value {
    Value::object(pairs)
}

// T-TLS-15-2
#[test]
fn result_read_part_header_and_bounds() {
    let lines: Vec<String> = (1..=171)
        .map(|n| format!("{n:03}{}", "x".repeat(96)))
        .collect();
    let kept = lines.join("\n") + "\n";
    assert_eq!(kept.len(), 17_100);
    let store = Arc::new(MemoryResults::new());
    wait(store.put(&SessionId::new("s1"), &CallId::new("c12"), &kept)).unwrap();
    let three = Value::Number(Number::Unsigned(3));
    let d = read(
        store.clone(),
        input(vec![("call", "c12".into()), ("part", three)]),
        2_048,
    );
    let t = text(&d);
    let mut rows = t.lines();
    assert_eq!(
        rows.next(),
        Some("call c12, part 3 of 9, bytes 3800-5699 of 17100")
    );
    let body: Vec<&str> = rows.collect();
    assert_eq!(
        body,
        lines[38..57].iter().map(String::as_str).collect::<Vec<_>>()
    );
    let ten = Value::Number(Number::Unsigned(10));
    let d = read(
        store,
        input(vec![("call", "c12".into()), ("part", ten)]),
        2_048,
    );
    assert_eq!(text(&d), "call c12 has 9 parts.");
    assert_eq!(d.error.unwrap().code, "tool.input");
}

// T-TLS-15-3
#[test]
fn result_read_find_lists_matching_lines() {
    let lines: Vec<String> = (1..=1000)
        .map(|n| match n {
            10 | 20 | 30 => format!("row {n} Invoice due"),
            _ => format!("row {n}"),
        })
        .collect();
    let store = Arc::new(MemoryResults::new());
    wait(store.put(
        &SessionId::new("s1"),
        &CallId::new("c12"),
        &lines.join("\n"),
    ))
    .unwrap();
    let d = read(
        store.clone(),
        input(vec![("call", "c12".into()), ("find", "invoice".into())]),
        2_048,
    );
    assert_eq!(
        text(&d),
        "line 10: row 10 Invoice due\nline 20: row 20 Invoice due\nline 30: row 30 Invoice due"
    );
    let d = read(
        store.clone(),
        input(vec![("call", "c12".into()), ("find", "zebra".into())]),
        2_048,
    );
    assert_eq!(text(&d), "No line of call c12 contains \"zebra\".");
    let d = read(store, input(vec![("call", "c99".into())]), 2_048);
    assert_eq!(d.error.unwrap().code, "result.unknown");
}
