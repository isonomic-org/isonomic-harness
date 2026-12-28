// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the loop itself spends on a step, and that it stays the same as a
//! thread grows.

use super::median;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::{Config, Input, Output, Session};
use harness_tools::{ToolDone, ToolOutput};
use std::time::{Duration, Instant};

/// The two thread lengths compared, in turns.
const SHORT: usize = 50;
const LONG: usize = 400;
/// The most the long thread's step may cost, in steps of the short one.
const RATIO: f64 = 12.0;

/// The overhead per step at the two lengths.
#[derive(Debug)]
pub struct StepOverhead {
    short_ms: f64,
    long_ms: f64,
}

impl StepOverhead {
    /// Whether the long thread's step costs at most [`RATIO`] short ones.
    pub fn linear(&self) -> bool {
        self.long_ms <= self.short_ms * RATIO
    }
}

impl std::fmt::Display for StepOverhead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "step_overhead: {:.3} ms at {SHORT} turns, {:.3} ms at {LONG} turns, ratio {:.1} (<= {RATIO}): {}",
            self.short_ms,
            self.long_ms,
            self.long_ms / self.short_ms,
            if self.linear() { "pass" } else { "FAIL" }
        )
    }
}

/// Measure both lengths, the median of five runs each.
pub fn measure() -> StepOverhead {
    let at = |turns| median((0..5).map(|_| loop_run(turns).0).collect());
    StepOverhead {
        short_ms: at(SHORT),
        long_ms: at(LONG),
    }
}

/// Whether the running step writes a summary.
fn summarising(s: &Session) -> bool {
    let last = s.events().iter().rev().find_map(|e| match &e.event {
        Event::StepStart(x) => Some(x.purpose.clone()),
        _ => None,
    });
    last == Some(Purpose::Summary)
}

/// A streamed event for the step that is running: the log's last
/// `step.start`.
fn model(s: &Session, event: ModelEvent) -> Input {
    let step = s.events().iter().rev().find_map(|e| match e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    Input::Model {
        step: step.expect("a step is running"),
        event,
    }
}

fn usage() -> Usage {
    Usage {
        input_tokens: 100,
        output_tokens: 10,
        ..Usage::default()
    }
}

/// The loop alone over `turns` turns: (ms per step, events, steps).
pub fn loop_run(turns: usize) -> (f64, usize, usize) {
    let preset = harness_preset::builtin("chat")
        .and_then(|(_, p)| p.preset)
        .expect("chat preset");
    let now_tool = ToolSpec {
        scope: None,
        name: "now".into(),
        description: "The time.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Engine,
        effects: vec![],
        concurrency: Concurrency::Parallel,
    };
    let cfg = Config::new(preset.clone(), Some(Profile::Standard), vec![now_tool]);
    let start = SessionStart {
        depth: 0,
        flags: None,
        memory_off: false,
        outside_frame: false,
        policy: None,
        class: SessionClass::Interactive,
        app: AppId::from("chat"),
        principal: Principal {
            kind: PrincipalKind::User,
            id: None,
        },
        preset: preset.reference.clone(),
        parent: None,
        profile: Some(Profile::Standard),
        model: None,
        limits: None,
        components: None,
    };
    let mut t: Millis = 1_794_646_800_000;
    let (mut s, _) = Session::create(cfg, SessionId::from("ses_report"), start, t);
    let mut spent = Duration::ZERO;
    let mut steps = 0;
    let mut feed = |s: &mut Session, input: Input| -> Vec<Output> {
        t += 50;
        let t0 = Instant::now();
        let out = s.handle(t, input);
        spent += t0.elapsed();
        out
    };
    for i in 0..turns {
        let ctx = RequestContext {
            instructions: Vec::new(),
            folders: Vec::new(),
            date: "2026-11-15".into(),
            time_zone: "America/New_York".into(),
            language: "en".into(),
            location: None,
        };
        feed(
            &mut s,
            Input::User {
                memory: None,
                content: vec![Block::text(format!("Question {i}: what time is it?"))],
                context: Some(ctx),
            },
        );
        // A thread past its budget is summarised before the reply.
        while summarising(&s) {
            let text = "Goal: the time. Done: it was given each time.";
            let input = model(&s, ModelEvent::Text(text.into()));
            feed(&mut s, input);
            let input = model(
                &s,
                ModelEvent::Done {
                    stop: ModelStop::End,
                    usage: usage(),
                },
            );
            feed(&mut s, input);
        }
        let input = model(
            &s,
            ModelEvent::ToolCall {
                tool: "now".into(),
                input: "{}".into(),
            },
        );
        feed(&mut s, input);
        let input = model(
            &s,
            ModelEvent::Done {
                stop: ModelStop::ToolUse,
                usage: usage(),
            },
        );
        let outs = feed(&mut s, input);
        let call = outs.iter().find_map(|o| match o {
            Output::RunTool { call, .. } => Some(call.call.clone()),
            _ => None,
        });
        if let Some(call) = call {
            feed(
                &mut s,
                Input::Tool {
                    call,
                    output: ToolOutput::Done(ToolDone::ok("10:00")),
                },
            );
        }
        let input = model(&s, ModelEvent::Text(format!("It is 10:00 (answer {i}).")));
        feed(&mut s, input);
        let input = model(
            &s,
            ModelEvent::Done {
                stop: ModelStop::End,
                usage: usage(),
            },
        );
        feed(&mut s, input);
        if i == 0 {
            // The title step.
            let input = model(&s, ModelEvent::Text("Time questions".into()));
            feed(&mut s, input);
            let input = model(
                &s,
                ModelEvent::Done {
                    stop: ModelStop::End,
                    usage: usage(),
                },
            );
            feed(&mut s, input);
        }
    }
    for e in s.events() {
        if matches!(e.event, Event::StepStart(_)) {
            steps += 1;
        }
    }
    (
        spent.as_secs_f64() * 1000.0 / steps as f64,
        s.events().len(),
        steps,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "perf: run by cargo xtask report"]
    fn step_overhead_is_linear() {
        let step = measure();
        assert!(step.linear(), "{step}");
    }
}
