// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shorthands for the asks fixture: turns and steps, an `ask_user`
//! question, an ask call and each way one ends.

use super::build::*;
use crate::recorder::{Ctx, Recorder};
use crate::tools;
use harness_core::ask::{ask_spec, ask_tool_spec};
use harness_core::*;

/// The ask tools the chat preset lists.
pub const LISTED: [&str; 4] = ["ask_form", "ask_decisions", "ask_time_slot", "ask_period"];

/// How long the chat preset waits for its app.
pub const CLIENT_TIMEOUT_MS: u64 = 600_000;

fn tool(name: &str) -> ToolSpec {
    ask_tool_spec(ask_spec(name).expect("an ask spec"))
}

/// What the session offers: `ask_user` and the listed ask tools.
pub fn offered() -> Vec<ToolSpec> {
    let mut all = vec![tools::ask_user()];
    all.extend(LISTED.iter().map(|n| tool(n)));
    all
}

/// Start a turn with the person's message, `after` milliseconds on.
pub fn begin(r: &mut Recorder, s: &mut Ctx, said: &str, after: u64) {
    r.advance(after);
    r.turn(s, Cause::User, None);
    r.user(s, said);
    r.context(s, None);
}

/// A reply step that goes on to call tools.
pub fn lead(r: &mut Recorder, s: &mut Ctx, said: &str, tools: Option<Vec<ToolSpec>>) {
    if s.step.is_some() {
        r.end_step(s, StepOutcome::ToolCalls);
    }
    r.step(s, Purpose::Reply, tools);
    let content = if said.is_empty() {
        Vec::new()
    } else {
        text(said)
    };
    r.reply(s, content, StopReason::ToolUse, None);
}

/// The reply that ends the turn.
pub fn close(r: &mut Recorder, s: &mut Ctx, said: &str) {
    r.end_step(s, StepOutcome::ToolCalls);
    r.step(s, Purpose::Reply, None);
    r.reply(s, text(said), StopReason::End, None);
    r.end_step(s, StepOutcome::Complete);
    r.end_turn(s, TurnStop::Done, None);
}

/// An `ask_user` question as the model words it.
pub struct Asked<'a> {
    pub prompt: &'a str,
    pub options: &'a [&'a str],
    pub multiple: bool,
    pub free_text: bool,
}

/// What the person did with an `ask_user` question.
pub enum Said<'a> {
    Picked(&'a [&'a str]),
    Text(&'a str),
    Skipped,
}

/// An `ask_user` call: its question, the person's answer and the result
/// the model reads.
pub fn ask_user(r: &mut Recorder, s: &mut Ctx, q: &Asked, said: Said, reads: &str) {
    let mut input = vec![("prompt", Value::from(q.prompt))];
    if !q.options.is_empty() {
        input.push(("options", Value::from(q.options.to_vec())));
        if q.multiple {
            input.push(("multiple", Value::from(true)));
        }
        if !q.free_text {
            input.push(("free_text", Value::from(false)));
        }
    }
    let id = r.id("cal");
    let spec = tools::ask_user();
    r.call(s, call(&id, &spec, Value::object(input), None));
    let question = QuestionId::new(r.id("qst"));
    let options = q.options.iter().enumerate().map(|(i, label)| Choice {
        id: (i + 1).to_string(),
        label: (*label).into(),
    });
    r.advance(40);
    r.emit(
        s,
        Event::Question(Question {
            question: question.clone(),
            call: Some(CallId::from(id.as_str())),
            prompt: q.prompt.into(),
            options: options.collect(),
            multiple: q.multiple,
            free_text: q.free_text,
        }),
    );
    r.advance(7_000);
    let (selected, text_said, skipped) = match said {
        Said::Picked(ids) => (ids.iter().map(|i| (*i).to_owned()).collect(), None, false),
        Said::Text(t) => (Vec::new(), Some(t.to_owned()), false),
        Said::Skipped => (Vec::new(), None, true),
    };
    r.emit(
        s,
        Event::Answer(Answer {
            question,
            selected,
            text: text_said,
            skipped,
            reason: None,
            by: by(DeciderScope::App, Some("chat")),
        }),
    );
    r.result(s, result(&id, ToolOutcome::Ok, text(reads)), 0);
}

/// An ask call with `input`; returns its call id.
pub fn ask(r: &mut Recorder, s: &mut Ctx, name: &str, input: &str) -> String {
    let id = r.id("cal");
    let input = serde_json::from_str(input).expect("fixture JSON");
    r.call(s, call(&id, &tool(name), input, None));
    id
}

/// The person answered after `ms`: the envelope with `values`.
pub fn answered(r: &mut Recorder, s: &mut Ctx, id: &str, values: &str, ms: u64) {
    let answer = format!(r#"{{"answered":true,"values":{values}}}"#);
    r.result(s, result(id, ToolOutcome::Ok, text(&answer)), ms);
}

/// As [`answered`], for a call already open for `open_ms` (its app was
/// away): the duration counts from the call.
pub fn answered_late(r: &mut Recorder, s: &mut Ctx, id: &str, values: &str, ms: u64, open_ms: u64) {
    let answer = format!(r#"{{"answered":true,"values":{values}}}"#);
    r.result_open(s, result(id, ToolOutcome::Ok, text(&answer)), ms, open_ms);
}

/// The person did not answer: `skipped` or `moved_on`, an ok result.
pub fn unanswered(r: &mut Recorder, s: &mut Ctx, id: &str, reason: &str, ms: u64) {
    let answer = format!(r#"{{"answered":false,"reason":"{reason}"}}"#);
    r.result(s, result(id, ToolOutcome::Ok, text(&answer)), ms);
}

/// The kit could not read the answer: its error, `ask.unreadable`.
pub fn unreadable(r: &mut Recorder, s: &mut Ctx, id: &str, ms: u64) {
    let said = "The answer could not be read; ask in words.";
    let mut res = result(id, ToolOutcome::Error, text(said));
    res.error = Some(ErrorInfo::new("ask.unreadable", said));
    r.result(s, res, ms);
}

/// The loop refused the input: `ask.invalid`, at once, with no duration.
pub fn refused(r: &mut Recorder, s: &mut Ctx, id: &str, reads: &str) {
    let mut res = result(id, ToolOutcome::Error, text(reads));
    res.error = Some(ErrorInfo::new("ask.invalid", reads));
    r.display_result(s, res);
}

fn status(r: &mut Recorder, s: &Ctx, status: SessionStatus) {
    let mut outside = s.clone();
    outside.step = None;
    r.emit(&outside, Event::SessionStatus(status));
}

/// The app went away with `id` open: awaiting client, with a deadline.
pub fn gone(r: &mut Recorder, s: &Ctx, id: &str) {
    let waiting = SessionStatus {
        mode: None,
        status: Status::AwaitingClient,
        reason: Some("The app that runs these tools is not connected.".into()),
        calls: vec![CallId::from(id)],
        deadline: Some(r.now() + CLIENT_TIMEOUT_MS),
    };
    status(r, s, waiting);
}

/// The app is back: active, and the deadlines are cleared.
pub fn back(r: &mut Recorder, s: &Ctx) {
    let active = SessionStatus {
        mode: None,
        status: Status::Active,
        reason: None,
        calls: Vec::new(),
        deadline: None,
    };
    status(r, s, active);
}

/// The deadline passed with the app still away: a readable timeout.
pub fn timed_out(r: &mut Recorder, s: &mut Ctx, id: &str, name: &str) {
    r.advance(CLIENT_TIMEOUT_MS);
    let said =
        format!("{name} did not run: the app that runs it is not connected. Nothing was changed.");
    let mut res = result(id, ToolOutcome::Timeout, text(&said));
    res.error = Some(ErrorInfo::new("client.gone", "The app is not connected."));
    r.display_result(s, res);
}
