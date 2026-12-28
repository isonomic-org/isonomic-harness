// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `notify`: its allowance, its refusals in order, and what the person's
//! window answered.

use harness_core::future::BoxFuture;
use harness_core::kits::notify_errors;
use harness_core::*;
use harness_toolkit::notify::{Allowance, FakeNotifier, NotifyKit, NotifyTool};
use harness_tools::{Kit, Tool, ToolCtx, ToolOutput};
use std::sync::Arc;

const MINUTE: Millis = 60_000;

fn poll<T>(mut f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("the fake answers at once"),
    }
}

fn cx(turn: &str, now: Millis) -> ToolCtx {
    ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now,
        child: None,
        result_cap: None,
        turn: Some(TurnId::from(turn)),
        asker: None,
        approved: false,
    }
}

fn run(tool: &dyn Tool, input: &str, cx: &ToolCtx) -> (Option<String>, String) {
    let input = Value::parse_json(input).unwrap();
    let ToolOutput::Done(d) = poll(tool.call(&input, cx)) else {
        panic!("notify never asks")
    };
    let text = d.content.iter().map(|b| match b {
        Block::Text { text } => text.as_str(),
        _ => "",
    });
    (d.error.map(|e| e.code), text.collect())
}

// T-KIT-20-1
#[test]
fn one_notification_a_turn_and_six_an_hour() {
    let mut a = Allowance::default();
    let calls = [0, 0, 5, 10, 15, 20, 25, 30, 61];
    let answers: Vec<bool> = calls
        .iter()
        .enumerate()
        .map(|(n, minute)| {
            // The second call is in the first one's turn.
            let turn = TurnId::from(format!("trn_{}", n.max(1)).as_str());
            a.take(&turn, minute * MINUTE)
        })
        .collect();
    let want = [true, false, true, true, true, true, true, false, true];
    assert_eq!(answers, want);
}

// T-KIT-20-2
#[test]
fn focused_window_posts_nothing() {
    let fake = Arc::new(FakeNotifier::new());
    fake.focused(true);
    let tool = NotifyTool::new(fake.clone());
    let (code, text) = run(&tool, r#"{"text":"Build finished"}"#, &cx("trn_1", 0));
    assert_eq!(
        (code, text.as_str()),
        (None, "Not needed: the window is in front")
    );
    assert!(fake.posts().is_empty());
}

#[test]
fn a_post_is_shown_with_the_app_as_its_default_title() {
    let fake = Arc::new(FakeNotifier::new());
    let tool = NotifyTool::new(fake.clone());
    let (_, text) = run(&tool, r#"{"text":"Build finished"}"#, &cx("trn_1", 0));
    assert_eq!(text, "Shown");
    let (app, _, title, body) = fake.posts().pop().unwrap();
    assert_eq!(
        (app.as_str(), title.as_str(), body.as_str()),
        ("chat", "chat", "Build finished")
    );
    let (code, text) = run(&tool, r#"{"text":"Again"}"#, &cx("trn_1", 1));
    assert_eq!(code.as_deref(), Some(notify_errors::TOO_OFTEN));
    assert_eq!(text, "already notified this turn");
}

#[test]
fn refusals_come_in_order_and_off_is_not_an_error() {
    let fake = Arc::new(FakeNotifier::new());
    let tool = NotifyTool::new(fake.clone());
    let c = cx("trn_1", 0);
    let long = format!(r#"{{"text":"{}"}}"#, "x".repeat(231));
    let title = format!(r#"{{"text":"ok","title":"{}"}}"#, "t".repeat(75));
    let cases = [
        (
            r#"{"text":"  "}"#.to_owned(),
            notify_errors::BLANK,
            "text is empty",
        ),
        (
            long,
            notify_errors::TOO_LONG,
            "text is 231 characters; the limit is 200",
        ),
        (
            title,
            notify_errors::TOO_LONG,
            "title is 75 characters; the limit is 60",
        ),
    ];
    for (input, code, text) in cases {
        let (got, said) = run(&tool, &input, &c);
        assert_eq!((got.as_deref(), said.as_str()), (Some(code), text));
    }
    fake.off(&AppId::from("chat"));
    let (code, text) = run(&tool, r#"{"text":"Done"}"#, &c);
    assert_eq!(code, None);
    assert_eq!(text, "Off: notifications are turned off for this app");
    assert!(fake.posts().is_empty());
}

#[test]
fn the_spec_is_321_bytes() {
    let spec = NotifyTool::new(Arc::new(FakeNotifier::new())).spec();
    let bytes = spec.name.len() + spec.description.len() + spec.input_schema.to_json().len();
    assert_eq!(bytes, 321);
    assert!(spec.effects.is_empty() && spec.scope.is_none());
}

#[test]
fn a_title_is_one_plain_line() {
    let fake = Arc::new(FakeNotifier::new());
    let tool = NotifyTool::new(fake.clone());
    let input = r#"{"text":"Done","title":"Build\u001b[31m\nready\u0007"}"#;
    run(&tool, input, &cx("trn_1", 0));
    let (_, _, title, _) = fake.posts().pop().unwrap();
    assert_eq!(title, "Build [31m ready");
}

// KIT-20 rule 6: a helper and a session a wake started are not offered
// the tool; a purged session's allowance goes with it.
#[test]
fn only_a_session_a_person_works_in_is_offered_notify() {
    let kit = NotifyKit::new(Arc::new(FakeNotifier::new()));
    let (app, s) = (AppId::from("chat"), SessionId::from("s1"));
    let names = |class: SessionClass| -> Vec<String> {
        let tools = kit.tools(&app, &s, &class);
        tools.iter().map(|t| t.spec().name).collect()
    };
    assert_eq!(names(SessionClass::Interactive), ["notify"]);
    assert!(names(SessionClass::Autonomous).is_empty());
    assert!(names(SessionClass::Delegated).is_empty());
    let tool = kit.tools(&app, &s, &SessionClass::Interactive).remove(0);
    let c = cx("trn_1", 0);
    assert_eq!(run(&*tool, r#"{"text":"One"}"#, &c).1, "Shown");
    let again = run(&*tool, r#"{"text":"Two"}"#, &c);
    assert_eq!(again.0.as_deref(), Some(notify_errors::TOO_OFTEN));
    kit.drop_sessions(std::slice::from_ref(&s));
    assert_eq!(run(&*tool, r#"{"text":"Three"}"#, &c).1, "Shown");
}
