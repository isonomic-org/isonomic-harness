// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The cap on a tool result as it is recorded: a long result keeps its
//! head and its tail around one marker line, never splits a character,
//! and a result of exactly the cap is kept whole.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;
use harness_tools::{limit_output, ToolDone};

const CAP: usize = 65_536;

/// The recorded text of a client tool result of `text`.
fn recorded(text: &str) -> String {
    let note = spec("note", ToolKind::Client, &[], Concurrency::Parallel);
    let mut d = Driver::new(vec![note]);
    d.user("Read the note.");
    d.call_tools(&[("note", "{}")]);
    let (call, spec) = d.runs[0].clone();
    assert_eq!(spec.kind, ToolKind::Client);
    d.tool_ok(&call.call, text);
    let result = d.last_of(|e| match e {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    let result = result.expect("a recorded result");
    d.reply("Done.");
    d.check();
    let texts: Vec<&str> = result
        .content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 1, "{:?}", result.content);
    texts[0].to_owned()
}

// T-RUN-10-1
#[test]
fn result_cut_keeps_head_and_tail() {
    let text: String = (0..100_000u32)
        .map(|i| (b'a' + (i % 26) as u8) as char)
        .collect();
    let got = recorded(&text);
    let marker = "\n[… 34464 bytes omitted …]\n";
    let want = format!("{}{marker}{}", &text[..49_152], &text[100_000 - 16_384..]);
    assert_eq!(got.len(), want.len());
    assert!(got == want, "the head, the marker line and the tail");
    assert!(got.len() <= CAP + 120);
}

/// A small seeded generator.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % bound.max(1)
    }
}

// T-RUN-10-2
#[test]
fn result_cut_is_valid_utf8() {
    const CHARS: [&str; 6] = ["a", " ", "\n", "é", "日本", "😀"];
    let mut lcg = Lcg(7);
    for case in 0..120 {
        let bytes = match case {
            0 => 0,
            1 => 200_000,
            _ => lcg.below(200_001) as usize,
        };
        let cap = 64 + lcg.below(65_536 - 64 + 1) as usize;
        let mut text = String::with_capacity(bytes + 4);
        while text.len() < bytes {
            let run = 1 + lcg.below(40);
            let c = CHARS[lcg.below(CHARS.len() as u64) as usize];
            for _ in 0..run {
                text.push_str(c);
            }
        }
        let done = limit_output(ToolDone::ok(&text), cap);
        let out: String = done
            .content
            .iter()
            .map(|b| match b {
                Block::Text { text } => text.as_str(),
                other => panic!("case {case}: {other:?}"),
            })
            .collect();
        // A `String` is valid UTF-8 by construction; the cut must also
        // land on character boundaries without a panic, as it did.
        assert!(std::str::from_utf8(out.as_bytes()).is_ok());
        assert!(
            out.len() <= cap + 120,
            "case {case}: {} bytes at cap {cap}",
            out.len()
        );
        if text.len() <= cap {
            assert_eq!(out, text, "case {case}");
        } else {
            let t = done.truncated.expect("marked as cut");
            assert!(t.head_bytes <= (cap * 3 / 4) as u64, "case {case}");
            assert!(t.tail_bytes <= (cap - cap * 3 / 4) as u64, "case {case}");
            assert!(out.starts_with(&text[..t.head_bytes as usize]));
            assert!(out.ends_with(&text[text.len() - t.tail_bytes as usize..]));
        }
    }
}

// T-RUN-10-3
#[test]
fn result_at_cap_is_whole() {
    let text = "0123456789abcdef".repeat(CAP / 16);
    assert_eq!(text.len(), CAP);
    let got = recorded(&text);
    assert_eq!(got, text);
    assert!(!got.contains("omitted"));
}

/// The log so far loaded again, as after a crash.
fn reload(d: &Driver, cfg: Config) -> Session {
    let id = d.s.id().clone();
    let (s, outs) = Session::resume(cfg, id, d.s.events().to_vec(), d.now + 1_000);
    let quiet = |o: &Output| matches!(o, Output::Event(_) | Output::Idle);
    assert!(outs.iter().all(quiet), "no tool runs: {outs:?}");
    s
}

/// The text of each call's result, in log order.
fn sealed(s: &Session) -> Vec<(ToolOutcome, String)> {
    let results = s.events().iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) => match &r.content[..] {
            [Block::Text { text }] => Some((r.outcome.clone(), text.clone())),
            other => panic!("{other:?}"),
        },
        _ => None,
    });
    results.collect()
}

/// What the sealed result of a call says is what the log can tell: a call
/// that waited for the person did not start; one that ran may have done
/// its work.
#[test]
fn unfinished_call_gets_unknown_outcome_result() {
    let cfg = || {
        let engine = |name: &str, effects: &[Effect]| {
            spec(name, ToolKind::Engine, effects, Concurrency::Parallel)
        };
        let tools = vec![
            engine("look", &[]),
            engine("send_email", &[Effect::ActsOutward]),
        ];
        Config::new(preset("test"), None, tools)
    };
    let mut d = Driver::with(cfg());
    d.user("Look, and send two.");
    d.call_tools(&[
        ("look", "{}"),
        ("send_email", r#"{"to":"a"}"#),
        ("send_email", r#"{"to":"b"}"#),
    ]);
    let open: Vec<ApprovalId> = (d.own().iter())
        .filter_map(|e| match &e.event {
            Event::ApprovalRequest(r) => Some(r.approval.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(open.len(), 2, "each send asks");
    // The first is allowed, and runs; the second is never answered.
    d.send(Input::Decision(ApprovalDecision {
        approval: open[0].clone(),
        decision: Decision::Allow,
        basis: Basis::User,
        by: Decider {
            scope: DeciderScope::Shell,
            app: None,
        },
        answer: None,
        reason: None,
        remember: None,
    }));
    assert_eq!(d.runs.len(), 2);
    let s = reload(&d, cfg());
    let cancelled = |t: &str| (ToolOutcome::Cancelled, t.to_owned());
    assert_eq!(
        sealed(&s),
        [
            cancelled(runtime::OUTCOME_UNKNOWN),
            cancelled(runtime::OUTCOME_UNKNOWN),
            cancelled(runtime::NOT_STARTED),
        ]
    );
    let closed: Vec<ApprovalId> = (s.events().iter())
        .filter_map(|e| match &e.event {
            Event::ApprovalDecision(d) if d.basis == Basis::Cancelled => Some(d.approval.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        closed,
        [open[1].clone()],
        "the open approval is closed once"
    );
    let end = s.events().iter().rev().find_map(|e| match &e.event {
        Event::TurnEnd(t) => Some(t.stop.clone()),
        _ => None,
    });
    assert_eq!(end, Some(TurnStop::Interrupted));
}
