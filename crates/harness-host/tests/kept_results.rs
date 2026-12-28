// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kept results: a cut result of a tool that keeps is read back through
//! `result_read` in its own session, and never from another.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_tools::{MemoryResults, Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The `now` tool, answering a text longer than any cap, kept when cut.
struct Long(ToolSpec);

impl Tool for Long {
    fn spec(&self) -> ToolSpec {
        self.0.clone()
    }
    fn call<'a>(&'a self, _: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        let text: String = (0..2_000)
            .map(|i| format!("line {i} of the answer\n"))
            .collect();
        Box::pin(async move { ToolOutput::Done(ToolDone::ok(text)) })
    }
    fn keeps(&self) -> bool {
        true
    }
}

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn results(m: &MemoryHost, s: &SessionId) -> Vec<ToolResult> {
    let all = m.log(s).into_iter().filter_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    all.collect()
}

fn first_text(r: &ToolResult) -> String {
    match r.content.first() {
        Some(Block::Text { text }) => text.clone(),
        other => panic!("{other:?}"),
    }
}

// T-TLS-15-4
#[test]
fn kept_text_is_not_readable_across_sessions() {
    let mut cfg = memory_config();
    cfg.profile = Some(Profile::Standard);
    let at = cfg
        .tools
        .iter()
        .position(|t| t.spec().name == "now")
        .unwrap();
    let spec = cfg.tools.remove(at).spec();
    cfg.tools.push(Arc::new(Long(spec)));
    let store = Arc::new(MemoryResults::new());
    let m = MemoryHost::builder()
        .config(cfg)
        .results(store.clone())
        .build();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = |m: &MemoryHost| {
        let f = m
            .host
            .create_session(&a, &PresetId::from("test"), CreateOptions::default());
        m.block_on(f).unwrap()
    };
    let (s1, s2) = (made(&m), made(&m));
    m.model.calls(&[("now", "{}")]);
    m.model.text("Long.");
    m.block_on(m.host.send(&a, &s1, say("Time?"))).unwrap();
    let kept = &results(&m, &s1)[0];
    let text = first_text(kept);
    let c1 = kept.call.clone();
    assert!(
        text.contains(&format!("kept as call {c1}; use result_read]")),
        "{text}"
    );

    // In its own session the rest is read back.
    m.model
        .calls(&[("result_read", &format!("{{\"call\":\"{c1}\",\"part\":2}}"))]);
    m.model.text("Read.");
    m.block_on(m.host.send(&a, &s1, say("More."))).unwrap();
    let all = results(&m, &s1);
    let read = all.last().unwrap();
    assert_eq!(read.outcome, ToolOutcome::Ok, "{read:?}");
    let got = first_text(read);
    assert!(got.contains(&format!("call {c1}, part 2 of ")), "{got}");
    let reads_before = store.reads().len();

    // Another session of the app cannot.
    m.model
        .calls(&[("result_read", &format!("{{\"call\":\"{c1}\"}}"))]);
    m.model.text("None.");
    m.block_on(m.host.send(&a, &s2, say("Read it."))).unwrap();
    let other = results(&m, &s2).pop().expect("a result");
    assert_eq!(
        other.error.as_ref().map(|e| e.code.as_str()),
        Some("result.unknown")
    );
    let reads = store.reads();
    assert!(
        reads[reads_before..].iter().all(|(s, _)| s != &s1),
        "{reads:?}"
    );
}
