// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the parent reads when a helper ends: a first line for how it
//! ended, a line that says whose account it is, and the helper's last
//! reply cut to the report cap.

use super::{HelperEnd, HelperRefusal, HelperStop};
use harness_core::kits::agents::errors;
use harness_core::{Block, Value};
use harness_tools::{limit_output, ToolDone};

/// The second line of every report.
pub const ACCOUNT_LINE: &str = "This is the helper's own account; check anything that matters.";
/// The third line when the helper made no reply.
pub const NO_REPORT: &str = "The helper produced no report.";
/// The smallest report cap, in bytes.
pub const REPORT_FLOOR: usize = 2000;

/// `max(REPORT_FLOOR, min(result_cap, room / 2 / running))`, `running` at
/// least 1.
pub fn report_cap(result_cap: usize, room: usize, running: usize) -> usize {
    let share = room / 2 / running.max(1);
    REPORT_FLOOR.max(result_cap.min(share))
}

/// The first line for a stop.
pub fn first_line(stop: &HelperStop) -> &'static str {
    match stop {
        HelperStop::Done => "The helper finished.",
        HelperStop::Tokens | HelperStop::Steps | HelperStop::Wall => "The helper ran out of room.",
        HelperStop::Stopped | HelperStop::Cancelled => "The helper was stopped.",
        HelperStop::Failed => "The helper failed.",
    }
}

/// `None` for `Done`, `delegate.stopped` for `Stopped`, else
/// `delegate.failed`.
pub fn code(stop: &HelperStop) -> Option<&'static str> {
    match stop {
        HelperStop::Done => None,
        HelperStop::Stopped => Some(errors::STOPPED),
        _ => Some(errors::FAILED),
    }
}

/// The meta of a result whose helper started.
fn meta(end: &HelperEnd) -> Value {
    let usage = Value::object([
        ("input_tokens", Value::from(end.usage.input_tokens)),
        ("output_tokens", Value::from(end.usage.output_tokens)),
    ]);
    Value::object([
        ("child", Value::from(end.child.as_str())),
        ("steps", Value::from(end.steps)),
        ("usage", usage),
        ("stop", Value::from(end.stop.as_str())),
        ("needed_person", Value::from(u64::from(end.needed_person))),
    ])
}

/// The parent's result for a finished helper.
pub fn report(end: &HelperEnd) -> ToolDone {
    let mut done = match end.stop {
        HelperStop::Cancelled => ToolDone::cancelled(),
        stop => {
            let reply = end.reply.clone().filter(|r| !r.trim().is_empty());
            let body = limit_output(ToolDone::ok(reply.as_deref().unwrap_or(NO_REPORT)), end.cap);
            let head = format!("{}\n{ACCOUNT_LINE}\n", first_line(&stop));
            let text = body.content.iter().filter_map(|b| match b {
                Block::Text { text } => Some(text.as_str()),
                _ => None,
            });
            let text: String = text.collect();
            let text = format!("{head}{text}");
            let mut done = match code(&stop) {
                None => ToolDone::ok(text),
                Some(code) => ToolDone::error(code, &text),
            };
            done.truncated = body.truncated;
            done
        }
    };
    done.meta = Some(meta(end));
    done
}

/// The parent's result for a refusal.
pub fn refusal(refusal: &HelperRefusal) -> ToolDone {
    let (code, text) = match refusal {
        HelperRefusal::Off => (
            errors::OFF,
            "Helpers are off here. Do this step yourself.".to_owned(),
        ),
        HelperRefusal::TooDeep { .. } => (
            errors::TOO_DEEP,
            "A helper cannot start a helper here. Do this step yourself.".to_owned(),
        ),
        HelperRefusal::TooMany { max } => (
            errors::TOO_MANY,
            format!(
                "Only {max} helper(s) can run at a time. Wait for it, or do this step yourself."
            ),
        ),
        HelperRefusal::Limit { max } => (
            errors::LIMIT,
            format!("This turn has used its {max} helpers. Do the rest yourself."),
        ),
        HelperRefusal::Failed(_) => (errors::FAILED, first_line(&HelperStop::Failed).to_owned()),
    };
    ToolDone::error(code, &text)
}
