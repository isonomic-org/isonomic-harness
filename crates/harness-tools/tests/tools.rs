// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The registry, guards, batches, output limits and the client lifecycle.

use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::*;
use std::sync::Arc;

struct Echo;

impl Tool for Echo {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "echo".into(),
            description: "Echo the text.".into(),
            input_schema: Value::object([
                ("type", Value::from("object")),
                (
                    "properties",
                    Value::object([
                        ("text", Value::object([("type", Value::from("string"))])),
                        ("times", Value::object([("type", Value::from("integer"))])),
                    ]),
                ),
                ("required", Value::from(vec!["text"])),
            ]),
            kind: ToolKind::Engine,
            effects: vec![],
            concurrency: Concurrency::Parallel,
            scope: None,
        }
    }

    fn call<'a>(&'a self, input: &'a Value, _cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        let text = input
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        ready(ToolOutput::Done(ToolDone::ok(text)))
    }
}

fn client_spec(name: &str) -> ToolSpec {
    ToolSpec {
        kind: ToolKind::Client,
        name: name.into(),
        ..Echo.spec()
    }
}

#[test]
fn guards_refuse_bad_input_with_a_readable_reason() {
    let spec = Echo.spec();
    let ok = Value::object([("text", Value::from("hi")), ("times", Value::from(2u64))]);
    assert!(guard(&spec, &ok, None).is_ok());
    let missing = Value::object([("times", Value::from(2u64))]);
    assert!(guard(&spec, &missing, None)
        .unwrap_err()
        .message
        .contains("`text`"));
    let wrong = Value::object([("text", Value::from(3u64))]);
    assert!(guard(&spec, &wrong, None)
        .unwrap_err()
        .message
        .contains("type string"));
    let float = Value::object([("text", Value::from("a")), ("times", Value::from(1.5))]);
    assert!(guard(&spec, &float, None).is_err());
    assert!(guard(&spec, &Value::Null, Some("{not json"))
        .unwrap_err()
        .message
        .contains("not valid JSON"));
}

#[test]
fn client_registration_is_scoped_and_refuses_other_kinds() {
    let mut r = Registry::new();
    r.add_engine(Arc::new(Echo));
    let docs = AppId::from("docs");
    let other = AppId::from("tables");
    r.register_client(
        &docs,
        vec![client_spec("insert_block"), client_spec("read_doc")],
    )
    .unwrap();
    assert_eq!(r.specs().len(), 3);
    assert_eq!(
        r.register_client(&docs, vec![Echo.spec()]),
        Err(RegistryError::NotClient("echo".into()))
    );
    assert_eq!(
        r.register_client(&other, vec![client_spec("insert_block")]),
        Err(RegistryError::Taken("insert_block".into()))
    );
    // A new registration replaces the app's earlier set.
    r.register_client(&docs, vec![client_spec("insert_block")])
        .unwrap();
    assert!(r.get("read_doc").is_none());
    assert!(matches!(
        r.get("insert_block").unwrap().handler,
        Handler::Client { .. }
    ));
    r.retain_named(&[]);
    assert!(r.get("echo").is_none());
    assert!(r.get("insert_block").is_some());
}

#[test]
fn batches_group_parallel_calls_and_isolate_serial_ones() {
    let c = |n: &str| CallId::from(n);
    let calls = vec![
        (c("a"), Concurrency::Parallel),
        (c("b"), Concurrency::Parallel),
        (c("s"), Concurrency::Serial),
        (c("d"), Concurrency::Parallel),
    ];
    assert_eq!(
        plan_batches(&calls),
        vec![vec![c("a"), c("b")], vec![c("s")], vec![c("d")]]
    );
}

#[test]
fn long_output_keeps_head_and_tail() {
    let long = "x".repeat(10_000);
    let done = limit_output(ToolDone::ok(long.clone()), 1_000);
    let t = done.truncated.unwrap();
    assert_eq!(t.original_bytes, 10_000);
    assert_eq!(t.head_bytes + t.tail_bytes, 1_000);
    let short = limit_output(ToolDone::ok("short"), 1_000);
    assert!(short.truncated.is_none());
}

#[test]
fn client_calls_wait_time_out_and_resume() {
    let mut cc = ClientCalls::new();
    let docs = AppId::from("docs");
    cc.start(
        CallId::from("c1"),
        docs.clone(),
        "insert_block".into(),
        None,
    );
    assert!(!cc.awaiting());
    assert_eq!(cc.gone(&docs, 1_000, 30_000), vec![CallId::from("c1")]);
    assert!(cc.awaiting());
    assert_eq!(cc.next_deadline(), Some(31_000));
    assert!(cc.expired(30_999).is_empty());
    let out = cc.expired(31_000);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].1.outcome, ToolOutcome::Timeout);
    assert!(
        !cc.finish(&CallId::from("c1")),
        "a late result is not accepted"
    );

    cc.start(
        CallId::from("c2"),
        docs.clone(),
        "insert_block".into(),
        None,
    );
    cc.gone(&docs, 5_000, 30_000);
    assert_eq!(cc.back(&docs), vec![CallId::from("c2")]);
    assert!(!cc.awaiting());
    assert!(cc.finish(&CallId::from("c2")));
}

#[test]
fn engine_tools_run() {
    let cx = ToolCtx {
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
        session: SessionId::from("s"),
        app: AppId::from("chat"),
        call: CallId::from("c"),
        now: 0,
        child: None,
    };
    let input = Value::object([("text", Value::from("hello"))]);
    let fut = Echo.call(&input, &cx);
    let waker = std::task::Waker::noop();
    let mut ctx = std::task::Context::from_waker(waker);
    let mut fut = fut;
    match fut.as_mut().poll(&mut ctx) {
        std::task::Poll::Ready(ToolOutput::Done(d)) => {
            assert_eq!(d.content, vec![Block::text("hello")])
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_output_limit_measures_every_block() {
    let big = Value::object([("rows", Value::from("r".repeat(5_000)))]);
    let small = Value::object([("ok", Value::from(true))]);
    let mut done = ToolDone::ok("x".repeat(2_000));
    done.content.push(Block::Json { value: big });
    done.content.push(Block::Json {
        value: small.clone(),
    });
    done.meta = Some(Value::from("kept"));
    let cut = limit_output(done.clone(), 1_000);
    // The block that fits stays; the large one is named and left out; the
    // text is cut to the room that remains.
    let Block::Text { text } = &cut.content[0] else {
        panic!("text first: {:?}", cut.content[0]);
    };
    assert!(text.contains("[A json block of 5"), "{text}");
    assert!(text.contains("bytes left out]"), "{text}");
    assert_eq!(cut.content[1..], [Block::Json { value: small }]);
    let t = cut.truncated.unwrap();
    assert!(t.original_bytes > 7_000);
    assert!(t.head_bytes + t.tail_bytes < 1_000);
    assert!(text.len() < 1_100, "{}", text.len());
    assert_eq!(cut.meta, done.meta);
    // Under the limit a result with other blocks is left as it is.
    assert_eq!(limit_output(done.clone(), 100_000), done);
    // Text alone is cut as before, joined by line breaks.
    let mut two = ToolDone::ok("a".repeat(700));
    two.content.push(Block::text("b".repeat(700)));
    let t = limit_output(two, 1_000).truncated.unwrap();
    assert_eq!(t.original_bytes, 1_401);
    assert_eq!(t.head_bytes + t.tail_bytes, 1_000);
}

#[test]
fn a_result_over_the_limit_keeps_its_blocks_in_order() {
    let json = |key: &str, text: String| Block::Json {
        value: Value::object([(key, Value::from(text))]),
    };
    let (first, second) = (json("a", "1".into()), json("b", "2".into()));
    let done = ToolDone {
        content: vec![
            Block::text("before"),
            first.clone(),
            Block::text("m".repeat(3_000)),
            json("rows", "r".repeat(5_000)),
            Block::text("between"),
            second.clone(),
            Block::text("after"),
        ],
        ..ToolDone::ok("")
    };
    let cut = limit_output(done, 1_000);
    // The blocks that stay stand where they stood, with the text around
    // them: the head before the first, the tail after the second.
    let text = |b: &Block| match b {
        Block::Text { text } => text.clone(),
        other => panic!("text expected: {other:?}"),
    };
    assert_eq!(cut.content.len(), 5, "{:?}", cut.content);
    assert_eq!(text(&cut.content[0]), "before");
    assert_eq!(cut.content[1], first);
    let middle = text(&cut.content[2]);
    assert!(middle.starts_with("mmm"), "{middle}");
    assert!(middle.contains("bytes left out]"), "{middle}");
    assert!(middle.ends_with("between"), "{middle}");
    assert_eq!(cut.content[3], second);
    assert_eq!(text(&cut.content[4]), "after");
    let t = cut.truncated.unwrap();
    assert!(t.head_bytes + t.tail_bytes < 1_000);
    assert!(middle.len() < 1_100, "{}", middle.len());

    // Text that lies wholly in what is left out goes; the blocks on
    // either side of it stay in their order.
    let done = ToolDone {
        content: vec![
            Block::text("h".repeat(2_000)),
            first.clone(),
            Block::text("gone"),
            second.clone(),
            Block::text("t".repeat(2_000)),
        ],
        ..ToolDone::ok("")
    };
    let cut = limit_output(done, 1_000);
    assert_eq!(cut.content.len(), 4, "{:?}", cut.content);
    assert!(text(&cut.content[0]).ends_with("bytes left out]\n"));
    assert_eq!(cut.content[1..3], [first, second]);
    assert_eq!(
        text(&cut.content[3]),
        "t".repeat(text(&cut.content[3]).len())
    );
    assert!(!text(&cut.content[3]).is_empty());
}

#[test]
fn a_client_call_with_no_answer_times_out_while_its_app_is_connected() {
    let mut cc = ClientCalls::new();
    let docs = AppId::from("docs");
    cc.start(
        CallId::from("c1"),
        docs.clone(),
        "insert_block".into(),
        Some(60_000),
    );
    // Connected: not awaiting, and no gone deadline to show.
    assert!(!cc.awaiting());
    assert_eq!(cc.next_deadline(), None);
    assert!(cc.expired(59_999).is_empty());
    let out = cc.expired(60_000);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].1.outcome, ToolOutcome::Timeout);
    assert_eq!(out[0].1.error.as_ref().unwrap().code, "client.timeout");
    // Coming back does not clear the time to answer by.
    cc.start(
        CallId::from("c2"),
        docs.clone(),
        "insert_block".into(),
        Some(90_000),
    );
    cc.gone(&docs, 61_000, 1_000_000);
    cc.back(&docs);
    assert_eq!(cc.expired(90_000).len(), 1);
}
