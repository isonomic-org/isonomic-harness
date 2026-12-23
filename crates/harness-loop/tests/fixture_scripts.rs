// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fixtures scripted by hand that a re-run from the log cannot drive
//! (their preset is an app's own, or the person asked for something the
//! log does not hold) against the loop itself: the same session driven
//! here writes the same events, times aside. And a session loaded from
//! any cut of a recorded log sends the request the log rebuilds.

mod common;
use common::*;
use harness_core::*;
use harness_log::history::request_for;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;
use harness_testkit::{fixtures, tools};

/// Events as JSON without what a run cannot reproduce: times.
fn timeless(events: &[SessionEvent]) -> Vec<serde_json::Value> {
    let strip = |e: &SessionEvent| {
        let mut v = serde_json::to_value(e).unwrap();
        let fields = v.as_object_mut().unwrap();
        for key in ["at", "duration_ms", "stream"] {
            fields.remove(key);
        }
        v
    };
    events.iter().map(strip).collect()
}

/// Drives the loop through the session `want` records: its messages, its
/// replies and its results, and what `before` sends ahead of a turn.
fn driven(cfg: Config, want: &[SessionEvent], before: impl Fn(&mut Driver, usize)) {
    let mut d = Driver::with_profile(cfg, Profile::Intel);
    let context = want.iter().find_map(|e| match &e.event {
        Event::System(s) => s.context.clone(),
        _ => None,
    });
    let mut turn = 0;
    for (n, e) in want.iter().enumerate() {
        match &e.event {
            Event::User(u) => {
                turn += 1;
                before(&mut d, turn);
                d.send(Input::User {
                    memory: None,
                    content: u.content.clone(),
                    context: context.clone(),
                });
            }
            Event::Assistant(a) => {
                for b in &a.content {
                    if let Block::Text { text } = b {
                        d.model(ModelEvent::Text(text.clone()));
                    }
                }
                let of = |x: &&SessionEvent| x.step == e.step;
                for x in want[n..].iter().filter(of) {
                    if let Event::ToolCall(c) = &x.event {
                        d.model(ModelEvent::ToolCall {
                            tool: c.tool.clone(),
                            input: "{}".into(),
                        });
                    }
                }
                let stop = match a.stop {
                    StopReason::ToolUse => ModelStop::ToolUse,
                    _ => ModelStop::End,
                };
                let usage = a.usage.unwrap();
                d.model(ModelEvent::Done { stop, usage });
            }
            Event::ToolResult(r) if r.outcome == ToolOutcome::Ok => {
                let [Block::Text { text }] = &r.content[..] else {
                    panic!("{r:?}")
                };
                d.tool_ok(&r.call, text);
            }
            _ => {}
        }
    }
    let ran = timeless(d.s.events());
    for (n, (want, ran)) in timeless(want).iter().zip(&ran).enumerate() {
        assert_eq!(ran, want, "event {}", n + 1);
    }
    assert_eq!(ran.len(), want.len());
    // What it sent is what the recorded log rebuilds, byte for byte.
    let steps = |e: &&SessionEvent| matches!(e.event, Event::StepStart(_));
    assert_eq!(d.requests.len(), want.iter().filter(steps).count());
    for (step, sent) in &d.requests {
        let rebuilt = request_for(want, step).unwrap();
        assert_eq!(rebuilt.bytes(), sent.bytes(), "step {step}");
    }
}

/// Loaded from a log cut after any event, the session seals what was open
/// and its next request is the one the log rebuilds, with nothing said of
/// a request before it.
#[test]
fn request_after_resume_matches_oracle() {
    let names = ["tool-heavy", "wrap-up", "compact-request"];
    for f in names.map(|n| fixtures::by_name(n).unwrap()) {
        let id = f.events[0].session.clone();
        // From the first turn on.
        for cut in 3..=f.events.len() {
            let what = format!("{} cut after event {cut}", f.name);
            let log = f.events[..cut].to_vec();
            let now = f.events[cut - 1].at + 1_000;
            let mut cfg = config();
            cfg.profile = Some(Profile::Intel);
            let (mut s, _) = Session::resume(cfg, id.clone(), log, now);
            let outs = s.handle(
                now + 1_000,
                Input::User {
                    memory: None,
                    content: vec![Block::text("Where were we?")],
                    context: Some(ctx(None)),
                },
            );
            let asked = outs.into_iter().find_map(|o| match o {
                Output::Request { step, request } => Some((step, request)),
                _ => None,
            });
            let (step, request) = asked.unwrap_or_else(|| panic!("{what}: no request"));
            let want = request_for(s.events(), &step).unwrap();
            assert!(request.bytes() == want.bytes(), "{what}");
            assert_eq!(request.hints.stable_prefix, None, "{what}");
        }
    }
}

fn config() -> Config {
    Config::new(preset("test"), None, vec![tools::now()]).with_context(32_768)
}

#[test]
fn a_wrapped_up_turn_replays() {
    let mut cfg = config();
    cfg.preset.reference = PresetRef {
        id: PresetId::from("three-steps"),
        version: 1,
    };
    cfg.preset.wrap_up = true;
    cfg.limits.steps = Some(3);
    driven(cfg, &fixtures::wrap_up().events, |_, _| {});
}

#[test]
fn requested_compaction_replays() {
    driven(config(), &fixtures::compact_request().events, |d, turn| {
        if turn == 13 {
            let outs = d.send(Input::Compact);
            let accepted = |o: &Output| matches!(o, Output::Report(Report::CompactAccepted { .. }));
            assert!(outs.iter().all(accepted), "{outs:?}");
        }
    });
}
