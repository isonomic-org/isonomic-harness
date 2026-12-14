// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! retry-overflow: on the built-in `test` preset (budget 2,000 tokens) and
//! the Intel profile (no summaries, the heuristic title), written exactly
//! as the loop writes it. The first reply fails with a rate limit whose
//! server asks for a 3,000 ms wait, and the retry answers after it. Twice
//! the model server then finds a request longer than its context: the
//! attempt and a failed step, the window shrunk to 85 and then 70
//! percent, the older clock list trimmed, and a new reply step that
//! answers.

use super::build::*;
use crate::recorder::{stream_for, Ctx, Recorder};
use crate::tools;
use harness_core::*;

/// The prompt of the built-in `test` preset.
const PROMPT: &str = "You are a test assistant.";
const MODEL: &str = "test:scripted";

fn usage(input: u64, output: u64) -> Usage {
    Usage {
        input_tokens: input,
        output_tokens: output,
        ..Usage::default()
    }
}

/// The office clocks at `hour` in New York: a result long enough to be
/// trimmed.
fn clocks(hour: u32) -> String {
    const OFFICES: &[(&str, i32)] = &[
        ("New York", 0),
        ("Toronto", 0),
        ("Chicago", -1),
        ("Denver", -2),
        ("Los Angeles", -3),
        ("Mexico City", -1),
        ("Bogota", 0),
        ("Sao Paulo", 2),
        ("Buenos Aires", 2),
        ("Dublin", 5),
        ("London", 5),
        ("Lisbon", 5),
        ("Madrid", 6),
        ("Paris", 6),
        ("Berlin", 6),
        ("Rome", 6),
        ("Warsaw", 6),
        ("Athens", 7),
        ("Istanbul", 8),
        ("Nairobi", 8),
        ("Dubai", 9),
        ("Mumbai", 10),
        ("Bangkok", 12),
        ("Singapore", 13),
        ("Tokyo", 14),
        ("Sydney", 16),
    ];
    let mut out =
        format!("Saturday, 14 November 2026, {hour:02}:00 (America/New_York, UTC-05:00). Offices:");
    for (city, shift) in OFFICES {
        let h = (hour as i32 + shift).rem_euclid(24);
        out.push_str(&format!(
            "\n{city} {h:02}:00, open 09:00-17:00, lunch 12:00-13:00, phones 08:30-18:00"
        ));
    }
    out
}

struct Script {
    r: Recorder,
    s: Ctx,
    turn_at: Millis,
    turn_usage: Usage,
    steps: u32,
}

impl Script {
    /// The person's message opens a turn.
    fn ask(&mut self, said: &str) {
        self.r.advance(30_000);
        self.r.turn(&mut self.s, Cause::User, None);
        self.turn_at = self.r.now();
        self.turn_usage = Usage::default();
        self.steps = 0;
        self.r.user(&mut self.s, said);
        self.r.context(&mut self.s, None);
    }

    /// A reply `step.start`; returns when it began. `counted`: the step
    /// counts against the step limit (one asking again after an overflow
    /// does not).
    fn step(&mut self, tools: Option<Vec<ToolSpec>>, counted: bool) -> Millis {
        self.s.step = Some(StepId::new(self.r.id("stp")));
        self.steps += u32::from(counted);
        let start = StepStart {
            purpose: Purpose::Reply,
            memory_policy: None,
            model: MODEL.into(),
            params: Params {
                max_output_tokens: 256,
                reasoning: Reasoning::Off,
                options: Default::default(),
            },
            tools,
        };
        self.r.emit(&self.s, Event::StepStart(start));
        self.r.now()
    }

    /// A failed request of the running step.
    fn attempt(&mut self, error: ErrorInfo, will_retry: bool) {
        self.r.advance(300);
        let attempt = Attempt {
            outcome: AttemptOutcome::Error,
            error: Some(error),
            content: Vec::new(),
            usage: None,
            retry: 0,
            will_retry,
        };
        self.r.emit(&self.s, Event::Attempt(attempt));
    }

    /// The reply of a step that began at `began`.
    fn reply(&mut self, began: Millis, say: &str, stop: StopReason, used: Usage) {
        let content = if say.is_empty() { vec![] } else { text(say) };
        let first = (self.r.now() - began + 450) as u32;
        let (stream, took) = stream_for(&content, self.s.rate, first);
        self.r
            .advance((began + u64::from(took)).saturating_sub(self.r.now()));
        let assistant = Assistant {
            content,
            stop,
            stream,
            usage: Some(used),
            continues: None,
        };
        self.r.emit(&self.s, Event::Assistant(assistant));
        self.turn_usage = self.turn_usage.plus(used);
    }

    fn end_step(&mut self, began: Millis, outcome: StepOutcome, used: Option<Usage>) {
        self.r.advance(20);
        let end = StepEnd {
            outcome,
            duration_ms: self.r.now() - began,
            usage: used,
        };
        self.r.emit(&self.s, Event::StepEnd(end));
        self.s.step = None;
    }

    /// A whole reply step that answers.
    fn answer(&mut self, began: Millis, say: &str, used: Usage) {
        self.reply(began, say, StopReason::End, used);
        self.end_step(began, StepOutcome::Complete, Some(used));
    }

    /// The reply of a step that calls `now`, and its long result.
    fn clock_call(&mut self, began: Millis, call_id: &str, hour: u32, used: Usage) {
        self.reply(began, "", StopReason::ToolUse, used);
        let input = Value::object(Vec::<(String, Value)>::new());
        self.r
            .call(&mut self.s, call(call_id, &tools::now(), input, None));
        let done = result(call_id, ToolOutcome::Ok, text(&clocks(hour)));
        self.r.result(&mut self.s, done, 2);
        self.end_step(began, StepOutcome::ToolCalls, Some(used));
    }

    /// The model server finds the running step's request too long: the
    /// attempt, the failed step, and the trim that makes room.
    fn overflow(&mut self, began: Millis, trim: Trim, before: u64, after: u64) {
        let error = ErrorInfo::new(
            runtime::errors::CONTEXT_OVERFLOW,
            "The request is larger than the model's context.",
        );
        self.attempt(error, true);
        self.end_step(began, StepOutcome::Failed, Some(Usage::default()));
        let through = self.r.events.last().map_or(0, |e| e.seq);
        let c = Compacted {
            through_seq: through,
            trimmed: vec![trim],
            summary: None,
            tokens_before: before,
            tokens_after: after,
        };
        self.r.emit(&self.s, Event::Compacted(c));
    }

    fn end_turn(&mut self) {
        self.r.advance(10);
        let end = TurnEnd {
            stop: TurnStop::Done,
            steps: self.steps,
            duration_ms: self.r.now() - self.turn_at,
            usage: self.turn_usage,
            reason: None,
            error: None,
            budget: None,
        };
        self.r.emit(&self.s, Event::TurnEnd(end));
    }
}

fn trim(call: &str, hour: u32) -> Trim {
    Trim {
        call: CallId::from(call),
        original_bytes: clocks(hour).len() as u64,
        head_bytes: 256,
        tail_bytes: 128,
    }
}

pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "test", Profile::Intel);
    s.model = MODEL.into();
    r.preset_prompt(&mut s, PROMPT);
    let mut x = Script {
        r,
        s,
        turn_at: 0,
        turn_usage: Usage::default(),
        steps: 0,
    };

    // Turn 1: a rate limit with the server's own wait, then the retry.
    x.ask("What time is it in each of our offices?");
    let began = x.step(Some(vec![tools::now()]), true);
    let limited = ErrorInfo::transient(
        runtime::errors::MODEL_RATE_LIMITED,
        "The model server is busy. Retry after 3000 ms.",
    )
    .retry_after(3_000);
    x.attempt(limited, true);
    x.r.advance(3_000);
    x.clock_call(began, "cal_0001", 4, usage(40, 6));
    let began = x.step(None, true);
    let say = "It is 04:00 in New York; the list has every office.";
    x.answer(began, say, usage(60, 18));
    x.end_turn();
    x.r.emit_title(
        &mut x.s,
        "What time is it in each of our",
        TitleSource::Heuristic,
    );

    // Turn 2: the clocks again; the next request overflows, so the window
    // is 85 percent of what it was and the first list is trimmed.
    x.ask("And an hour from now?");
    let began = x.step(None, true);
    x.clock_call(began, "cal_0002", 5, usage(70, 6));
    let began = x.step(None, true);
    x.overflow(began, trim("cal_0001", 4), 1_451, 960);
    let began = x.step(None, false);
    x.answer(
        began,
        "At 05:00 in New York, Tokyo is at 19:00.",
        usage(80, 16),
    );
    x.end_turn();

    // Turn 3: a second overflow; the window is 70 percent of what it was
    // and the second list is trimmed.
    x.ask("Which offices are open then?");
    let began = x.step(None, true);
    x.clock_call(began, "cal_0003", 6, usage(90, 6));
    let began = x.step(None, true);
    x.overflow(began, trim("cal_0002", 5), 1_649, 1_158);
    let began = x.step(None, false);
    x.answer(began, "Sydney and Tokyo are open.", usage(100, 8));
    x.end_turn();
    x.r.finish()
}
