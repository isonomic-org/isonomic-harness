// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session scripted by hand as the loop writes it, on the test preset's
//! prompt and model: turns, reply steps, clock calls and their results.

use super::build::*;
use crate::recorder::{stream_for, Ctx, Recorder};
use crate::tools;
use harness_core::*;

/// The prompt of the built-in `test` preset.
pub const PROMPT: &str = "You are a test assistant.";
pub const MODEL: &str = "test:scripted";

pub fn usage(input: u64, output: u64) -> Usage {
    Usage {
        input_tokens: input,
        output_tokens: output,
        ..Usage::default()
    }
}

/// The office clocks at `hour` in New York: a result long enough to be
/// trimmed.
pub fn clocks(hour: u32) -> String {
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

pub struct Script {
    pub r: Recorder,
    pub s: Ctx,
    pub turn_at: Millis,
    pub turn_usage: Usage,
    pub steps: u32,
}

impl Script {
    /// An interactive session on the built-in `test` preset.
    pub fn on_test(profile: Profile) -> Self {
        Self::on("test", profile)
    }

    /// An interactive session on `preset`, with the test preset's prompt.
    pub fn on(preset: &str, profile: Profile) -> Self {
        let mut r = Recorder::new();
        let mut s = interactive(&mut r, "chat", preset, profile);
        s.model = MODEL.into();
        r.preset_prompt(&mut s, PROMPT);
        Script {
            r,
            s,
            turn_at: 0,
            turn_usage: Usage::default(),
            steps: 0,
        }
    }

    /// The person's message opens a turn.
    pub fn ask(&mut self, said: &str) {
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
    pub fn step(&mut self, tools: Option<Vec<ToolSpec>>, counted: bool) -> Millis {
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
            vision: false,
        };
        self.r.emit(&self.s, Event::StepStart(start));
        self.r.now()
    }

    /// A failed request of the running step.
    pub fn attempt(&mut self, error: ErrorInfo, will_retry: bool) {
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
    pub fn reply(&mut self, began: Millis, say: &str, stop: StopReason, used: Usage) {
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

    pub fn end_step(&mut self, began: Millis, outcome: StepOutcome, used: Option<Usage>) {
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
    pub fn answer(&mut self, began: Millis, say: &str, used: Usage) {
        self.reply(began, say, StopReason::End, used);
        self.end_step(began, StepOutcome::Complete, Some(used));
    }

    /// The reply of a step that calls `now`, and its long result.
    pub fn clock_call(&mut self, began: Millis, call_id: &str, hour: u32, used: Usage) {
        self.now_call(began, call_id, &clocks(hour), used);
    }

    /// The reply of a step that calls `now`, with no result yet.
    pub fn open_call(&mut self, began: Millis, call_id: &str, used: Usage) {
        self.reply(began, "", StopReason::ToolUse, used);
        let input = Value::object(Vec::<(String, Value)>::new());
        self.r
            .call(&mut self.s, call(call_id, &tools::now(), input, None));
    }

    /// The reply of a step that calls `now`, and the result `said`.
    pub fn now_call(&mut self, began: Millis, call_id: &str, said: &str, used: Usage) {
        self.open_call(began, call_id, used);
        let done = result(call_id, ToolOutcome::Ok, text(said));
        self.r.result(&mut self.s, done, 2);
        self.end_step(began, StepOutcome::ToolCalls, Some(used));
    }

    /// The model server finds the running step's request too long: the
    /// attempt, the failed step, and the trim that makes room.
    pub fn overflow(&mut self, began: Millis, trim: Trim, before: u64, after: u64) {
        let error = ErrorInfo::new(
            runtime::errors::CONTEXT_OVERFLOW,
            "The request is larger than the model's context.",
        );
        self.attempt(error, true);
        self.end_step(began, StepOutcome::Failed, Some(Usage::default()));
        self.compacted(vec![trim], before, after);
    }

    /// Results trimmed before the next step, from `before` to `after`
    /// tokens.
    pub fn compacted(&mut self, trimmed: Vec<Trim>, before: u64, after: u64) {
        let through = self.r.events.last().map_or(0, |e| e.seq);
        let c = Compacted {
            through_seq: through,
            trimmed,
            summary: None,
            tokens_before: before,
            tokens_after: after,
        };
        self.r.emit(&self.s, Event::Compacted(c));
    }

    /// The turn ends done.
    pub fn end_turn(&mut self) {
        self.end_turn_as(TurnStop::Done, None, None);
    }

    pub fn end_turn_as(&mut self, stop: TurnStop, reason: Option<&str>, budget: Option<BudgetHit>) {
        self.r.advance(10);
        let end = TurnEnd {
            stop,
            steps: self.steps,
            duration_ms: self.r.now() - self.turn_at,
            usage: self.turn_usage,
            reason: reason.map(str::to_owned),
            error: None,
            budget,
        };
        self.r.emit(&self.s, Event::TurnEnd(end));
    }
}

pub fn trim(call: &str, hour: u32) -> Trim {
    Trim {
        call: CallId::from(call),
        original_bytes: clocks(hour).len() as u64,
        head_bytes: 256,
        tail_bytes: 128,
    }
}
