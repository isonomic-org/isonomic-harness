// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `now` in a named zone, and the close names offered for one not known.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::{close_zones, FixedZone, Now, ZoneTable, UNKNOWN_ZONE};
use harness_tools::{Tool, ToolCtx, ToolOutput};
use std::sync::Arc;

/// 2026-11-15T14:30:00Z.
const AT: Millis = 1_794_753_000_000;

fn poll<T>(mut f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("now answers at once"),
    }
}

fn run(tool: &Now, input: &str) -> (Option<String>, String) {
    let cx = ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from("cal_0001"),
        now: AT,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
    };
    let input = Value::parse_json(input).unwrap();
    let ToolOutput::Done(d) = poll(tool.call(&input, &cx)) else {
        panic!("now never asks")
    };
    let text = d.content.iter().map(|b| match b {
        Block::Text { text } => text.as_str(),
        _ => "",
    });
    (d.error.map(|e| e.code), text.collect())
}

fn table(zones: &[(&str, i32)]) -> Now {
    Now::new(Arc::new(ZoneTable {
        local: FixedZone {
            name: "America/New_York".into(),
            offset_minutes: -300,
        },
        zones: zones.iter().map(|(n, o)| ((*n).to_owned(), *o)).collect(),
    }))
}

// T-KIT-23-1
#[test]
fn now_formats_a_named_zone() {
    let now = table(&[("Asia/Tokyo", 540)]);
    let (code, text) = run(&now, r#"{"zone":" asia/tokyo "}"#);
    assert_eq!(code, None);
    assert_eq!(
        text,
        "Sunday, 15 November 2026, 23:30 (Asia/Tokyo, UTC+09:00)"
    );
}

// T-KIT-23-2
#[test]
fn unknown_zone_suggests_close_names() {
    let now = table(&[
        ("Asia/Tokyo", 540),
        ("Asia/Tomsk", 420),
        ("Europe/Paris", 60),
    ]);
    let (code, text) = run(&now, r#"{"zone":"Tokyo"}"#);
    assert_eq!(code.as_deref(), Some(UNKNOWN_ZONE));
    assert_eq!(text, "unknown zone Tokyo; did you mean Asia/Tokyo");
    let (_, text) = run(&now, r#"{"zone":"Xx"}"#);
    assert_eq!(text, "unknown zone Xx; use a name like Europe/Paris");
}

// T-KIT-23-3
#[test]
fn now_without_a_zone_is_unchanged() {
    let now = Now::new(Arc::new(FixedZone {
        name: "America/New_York".into(),
        offset_minutes: -300,
    }));
    let (_, text) = run(&now, "{}");
    assert_eq!(
        text,
        "Sunday, 15 November 2026, 09:30 (America/New_York, UTC-05:00)"
    );
}

#[test]
fn close_names_hold_the_input_then_differ_by_two_edits() {
    let zones: Vec<String> = [
        "Europe/Paris",
        "America/Lima",
        "Europe/Pariss",
        "Asia/Tokyo",
    ]
    .iter()
    .map(|z| (*z).to_owned())
    .collect();
    assert_eq!(
        close_zones("paris", &zones),
        ["Europe/Paris", "Europe/Pariss"]
    );
    assert_eq!(close_zones("Lina", &zones), ["America/Lima"]);
    assert!(close_zones("Zzzzzz", &zones).is_empty());
}
