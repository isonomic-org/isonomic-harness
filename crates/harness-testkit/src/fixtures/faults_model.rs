// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! faults-model: on the built-in `test` preset and the Intel profile (so
//! the title is the heuristic one), the model failing in the ways the loop
//! retries or gives up on, written exactly as the loop writes them: a
//! stream closed after partial text, a server that cannot be reached and
//! one that is busy, a tool call whose input is not JSON, a server error
//! three times over, and a reply cut at its token limit.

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

/// `step.start` of a reply step as the `test` preset sets it.
fn step(r: &mut Recorder, s: &mut Ctx, tools: Option<Vec<ToolSpec>>) -> Millis {
    s.step = Some(StepId::new(r.id("stp")));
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
    r.emit(s, Event::StepStart(start));
    r.now()
}

/// A failed request: `retry` of the step, retried unless it is the last.
fn attempt(r: &mut Recorder, s: &mut Ctx, error: ErrorInfo, retry: u32, partial: Option<&str>) {
    r.advance(if partial.is_some() { 1400 } else { 300 });
    let content = partial.map(text).unwrap_or_default();
    let will_retry = retry < 2;
    let attempt = Attempt {
        outcome: AttemptOutcome::Error,
        error: Some(error),
        content,
        usage: None,
        retry,
        will_retry,
    };
    r.emit(s, Event::Attempt(attempt));
}

/// The kept reply of a step that began at `began`.
fn reply(r: &mut Recorder, s: &mut Ctx, began: Millis, say: &str, stop: StopReason, used: Usage) {
    let content = if say.is_empty() { vec![] } else { text(say) };
    let first = (r.now() - began + 450) as u32;
    let (stream, took) = stream_for(&content, s.rate, first);
    r.advance((began + u64::from(took)).saturating_sub(r.now()));
    let assistant = Assistant {
        content,
        stop,
        stream,
        usage: Some(used),
        continues: None,
    };
    r.emit(s, Event::Assistant(assistant));
}

fn end_step(r: &mut Recorder, s: &mut Ctx, began: Millis, outcome: StepOutcome, used: Usage) {
    r.advance(20);
    let end = StepEnd {
        outcome,
        duration_ms: r.now() - began,
        usage: Some(used),
    };
    r.emit(s, Event::StepEnd(end));
    s.step = None;
}

fn end_turn(r: &mut Recorder, s: &mut Ctx, began: Millis, end: TurnEnd) {
    r.advance(10);
    let end = TurnEnd {
        duration_ms: r.now() - began,
        ..end
    };
    r.emit(s, Event::TurnEnd(end));
}

/// A turn's `turn.end` with no reason, error or budget.
fn ended(stop: TurnStop, steps: u32, used: Usage) -> TurnEnd {
    TurnEnd {
        stop,
        steps,
        duration_ms: 0,
        usage: used,
        reason: None,
        error: None,
        budget: None,
    }
}

/// The person's message opens a turn; returns when it began.
fn ask(r: &mut Recorder, s: &mut Ctx, said: &str) -> Millis {
    r.turn(s, Cause::User, None);
    let began = r.now();
    r.user(s, said);
    r.context(s, None);
    began
}

pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "test", Profile::Intel);
    s.model = MODEL.into();
    r.preset_prompt(&mut s, PROMPT);
    let failed = |code: &str, message: &str| ErrorInfo::transient(code, message);

    // Turn 1: the stream closes after partial text; the retry answers.
    let t = ask(&mut r, &mut s, "hi");
    let began = step(&mut r, &mut s, Some(vec![tools::now()]));
    let closed = failed("model.stream_closed", "The model stream closed early.");
    attempt(&mut r, &mut s, closed, 0, Some("half"));
    reply(
        &mut r,
        &mut s,
        began,
        "whole",
        StopReason::End,
        usage(31, 2),
    );
    end_step(&mut r, &mut s, began, StepOutcome::Complete, usage(31, 2));
    end_turn(&mut r, &mut s, t, ended(TurnStop::Done, 1, usage(31, 2)));
    r.emit_title(&mut s, "hi", TitleSource::Heuristic);

    // Turn 2: unreachable, then busy, then a call; a call whose input is
    // not JSON, which the loop answers itself; then the answer.
    r.advance(6_000);
    let t = ask(&mut r, &mut s, "what time is it");
    let began = step(&mut r, &mut s, None);
    let reset = failed(
        "model.unreachable",
        "The model server could not be reached.",
    );
    attempt(&mut r, &mut s, reset, 0, None);
    let busy = failed(
        "model.rate_limited",
        "The model server is busy. Retry after 2000 ms.",
    );
    attempt(&mut r, &mut s, busy, 1, None);
    let first = usage(58, 4);
    reply(&mut r, &mut s, began, "", StopReason::ToolUse, first);
    r.call(
        &mut s,
        call(
            "cal_0001",
            &tools::now(),
            Value::object(Vec::<(String, Value)>::new()),
            None,
        ),
    );
    let now = "Saturday, 14 November 2026, 04:00 (America/New_York, UTC-05:00)";
    r.result(&mut s, result("cal_0001", ToolOutcome::Ok, text(now)), 2);
    end_step(&mut r, &mut s, began, StepOutcome::ToolCalls, first);

    let began = step(&mut r, &mut s, None);
    let second = usage(84, 6);
    reply(&mut r, &mut s, began, "", StopReason::ToolUse, second);
    let mut bad = call("cal_0002", &tools::now(), Value::Null, None);
    bad.input_raw = Some("{\"zone\": ".into());
    r.call(&mut s, bad);
    let why = "The call to now was cut off before its input ended. Make the call again with a \
               shorter input.";
    let mut refused = result("cal_0002", ToolOutcome::Error, text(why));
    refused.error = Some(ErrorInfo::new("tool.cut", why));
    r.display_result(&mut s, refused);
    end_step(&mut r, &mut s, began, StepOutcome::ToolCalls, second);

    let began = step(&mut r, &mut s, None);
    let third = usage(112, 4);
    reply(
        &mut r,
        &mut s,
        began,
        "It is 04:00.",
        StopReason::End,
        third,
    );
    end_step(&mut r, &mut s, began, StepOutcome::Complete, third);
    let all = first.plus(second).plus(third);
    end_turn(&mut r, &mut s, t, ended(TurnStop::Done, 3, all));

    // Turn 3: the server fails three times; the step and the turn fail.
    r.advance(9_000);
    let t = ask(&mut r, &mut s, "again");
    let began = step(&mut r, &mut s, None);
    let server = failed("model.server_error", "The model server failed.");
    for retry in 0..3 {
        attempt(&mut r, &mut s, server.clone(), retry, None);
    }
    end_step(&mut r, &mut s, began, StepOutcome::Failed, Usage::default());
    let mut end = ended(TurnStop::Failed, 1, Usage::default());
    end.reason = Some(server.message.clone());
    end.error = Some(server);
    end_turn(&mut r, &mut s, t, end);

    // Turn 4: the reply reaches its token limit; the turn ends with it.
    r.advance(12_000);
    let t = ask(&mut r, &mut s, "long");
    let began = step(&mut r, &mut s, None);
    let cut = usage(140, 256);
    reply(&mut r, &mut s, began, "cut", StopReason::MaxTokens, cut);
    end_step(&mut r, &mut s, began, StepOutcome::Complete, cut);
    end_turn(&mut r, &mut s, t, ended(TurnStop::Done, 1, cut));
    r.finish()
}
