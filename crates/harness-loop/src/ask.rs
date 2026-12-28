// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ask calls: client tools named by an ask spec (`docs/ask.md`). The input
//! is validated in full against the spec before the call reaches the app.
//! The first failure for a tool in a turn returns the reason, so the model
//! may call again; a second returns "Ask in words instead.". A valid call
//! goes on as any client call does: it stays open until the app answers,
//! with the same awaiting-client deadline and resume. A turn puts at most
//! [`ASKS_PER_TURN`](harness_core::components::ASKS_PER_TURN) asks to the
//! person; a further call gets `ask.limit` and "Ask in words instead."
//! before its input is read (`docs/components.md`).

use crate::machine::Session;
use crate::*;
use harness_core::ask;
use harness_core::components::{self, Kind, Pick};
use harness_tools::ToolDone;

/// The error code of an ask call whose input was refused.
pub const ASK_INVALID: &str = "ask.invalid";
/// What the model is told when an ask tool's input fails a second time in
/// one turn, or the turn has asked as often as it may.
pub const ASK_IN_WORDS: &str = components::ASK_IN_WORDS;

/// The error code of a question refused after two skipped questions.
pub const ASK_DISMISSED: &str = harness_core::kits::agents::errors::ASK_DISMISSED;
/// What the model is told then.
pub(crate) const DISMISSED: &str =
    "The person skipped two questions in this turn. Go on without asking.";
/// The result of a question the person skipped.
pub(crate) const SKIPPED: &str = "The person skipped this question.";

/// Whether `spec` is an ask tool: a client tool named by a known ask spec.
pub(crate) fn is_ask(spec: &ToolSpec) -> bool {
    spec.kind == ToolKind::Client && ask::ask_spec(&spec.name).is_some()
}

/// Whether a recorded call is to an ask tool.
pub(crate) fn is_ask_call(call: &ToolCall) -> bool {
    call.kind == ToolKind::Client && ask::ask_spec(&call.tool).is_some()
}

/// The error codes of the loop's refusals of a call before it runs: the
/// step's call cap, an unknown tool, the guard, an ask's input and the
/// turn's ask limit.
const REFUSALS: [&str; 5] = [
    runtime::errors::TOOL_TOO_MANY,
    "tool.unknown",
    "tool.input",
    ASK_INVALID,
    components::ASK_LIMIT,
];

/// Whether the loop ended a call before it reached its tool: refused or
/// denied, with no duration. Such an ask uses none of the turn's asks.
pub(crate) fn refused_first(r: &ToolResult) -> bool {
    let refused = r.outcome == ToolOutcome::Denied
        || r.error
            .as_ref()
            .is_some_and(|e| REFUSALS.contains(&e.code.as_str()));
    r.duration_ms.is_none() && refused
}

/// The tool the loop offers and runs for an ask tool the app registered:
/// the spec harness-core defines for that name, whatever the app sent, so
/// the model sees the schema that is enforced and asks stay serial.
///
/// One thing is kept from what the app sent: the host's mark on the tools
/// of an app that is not first-party (`ingests_untrusted_content`), since
/// the answer comes back through that app.
pub(crate) fn canonical(spec: &ToolSpec) -> Option<ToolSpec> {
    let known = ask::ask_spec(&spec.name)?;
    if spec.kind != ToolKind::Client {
        return None;
    }
    let mut canonical = ask::ask_tool_spec(known);
    let untrusted = Effect::IngestsUntrustedContent;
    if spec.effects.contains(&untrusted) && !canonical.effects.contains(&untrusted) {
        canonical.effects.push(untrusted);
    }
    Some(canonical)
}

impl Session {
    /// The result that ends an ask call whose input is refused; `None`
    /// for valid input, which goes to the app.
    pub(crate) fn ask_refusal(&self, rec: &ToolCall) -> Option<ToolDone> {
        let limits = self.cfg.turn_limits();
        if let Pick::Limit { code, message } =
            components::pick_within(Kind::Ask, self.turn_use(), limits)
        {
            return Some(ToolDone::error(code, &message));
        }
        let checked = match rec.input_raw {
            Some(_) => Err(format!("{}: the input is not JSON.", rec.tool)),
            None => ask::validate(&rec.tool, &rec.input).map_err(|e| e.reason),
        };
        let reason = checked.err()?;
        Some(if self.ask_retried(&rec.tool) {
            ToolDone::error(ASK_INVALID, ASK_IN_WORDS)
        } else {
            ToolDone::error(ASK_INVALID, &reason)
        })
    }

    /// Whether the person skipped [`ASK_SKIPS_MAX`] `ask_user` questions
    /// in this turn, counted from the log: then no further question is
    /// shown.
    ///
    /// [`ASK_SKIPS_MAX`]: harness_core::ask::user::ASK_SKIPS_MAX
    pub(crate) fn questions_dismissed(&self) -> bool {
        let mut skipped = Vec::new();
        let mut count = 0;
        for e in self.events.iter().rev() {
            match &e.event {
                Event::TurnStart(_) => break,
                Event::ToolResult(r)
                    if r.outcome == ToolOutcome::Ok && r.content == [Block::text(SKIPPED)] =>
                {
                    skipped.push(r.call.clone());
                }
                Event::ToolCall(c) if c.tool == "ask_user" && skipped.contains(&c.call) => {
                    count += 1;
                }
                _ => {}
            }
        }
        count >= harness_core::ask::user::ASK_SKIPS_MAX
    }

    /// Whether a call to `tool` was already refused in this turn.
    fn ask_retried(&self, tool: &str) -> bool {
        let mut refused = Vec::new();
        for e in self.events.iter().rev() {
            match &e.event {
                Event::TurnStart(_) => break,
                // The loop's own refusal: an app's result has a duration.
                Event::ToolResult(r)
                    if r.duration_ms.is_none()
                        && r.error.as_ref().is_some_and(|x| x.code == ASK_INVALID) =>
                {
                    refused.push(r.call.clone());
                }
                Event::ToolCall(c) if c.tool == tool && refused.contains(&c.call) => {
                    return true;
                }
                _ => {}
            }
        }
        false
    }
}
