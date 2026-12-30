// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ask widgets: tools the model calls to ask the person something through
//! a component (a short form, quick decisions, a time slot, a period, an
//! amount). An ask is a client tool: the host validates its input, the
//! owning app shows the component, and the person's answer comes back as
//! the call's result. The reference is `docs/ask.md`.
//!
//! Specs are versioned with the event schema, as display specs are: each
//! records the revision that added it. After the v1 freeze a spec changes
//! only additively; a breaking change is a new tool name. `ask_user` is
//! not one of them: it stays an engine tool.

mod cross;
pub mod user;

use crate::display::{json, validate as schema, ActionSpec, Tier};
use crate::value::Value;
use crate::{Concurrency, ToolKind, ToolSpec};
use std::sync::OnceLock;

/// One ask widget: its tool name, its line for the model, the strict JSON
/// schema of its input and the JSON schema of the answer the app returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskSpec {
    /// The tool name the model calls, such as `ask_form`.
    pub name: &'static str,
    /// One line, for the model.
    pub description: &'static str,
    /// The input's JSON schema, as JSON text.
    pub schema: &'static str,
    /// The JSON schema of the answer the app returns, as JSON text.
    pub answer: &'static str,
    /// The schema revision that added it.
    pub since_revision: u32,
    /// Core, or the widget tier.
    pub tier: Tier,
    /// Actions besides the answer; none for every ask today.
    pub actions: &'static [ActionSpec],
    /// The short input schema offered to the model, as JSON text. The
    /// strict `schema` still checks every call.
    pub offer: &'static str,
}

/// Every ask widget this build knows, in a fixed order: the core widgets,
/// then the widget tier.
pub const ASK_SPECS: &[AskSpec] = &[
    AskSpec {
        name: "ask_form",
        description: "Ask the person to fill in a short form of 1 to 6 fields. \
A field's kind: text, email, number, note, select, choice or checkbox.",
        schema: include_str!("../../schema/ask/ask_form.v1.json"),
        answer: include_str!("../../schema/ask/ask_form.answer.v1.json"),
        since_revision: 1,
        tier: Tier::Core,
        actions: &[],
        offer: include_str!("../../schema/ask/ask_form.offer.v1.json"),
    },
    AskSpec {
        name: "ask_decisions",
        description: "Ask the person to make one to five quick either-or decisions. \
primary and secondary are the two button texts.",
        schema: include_str!("../../schema/ask/ask_decisions.v1.json"),
        answer: include_str!("../../schema/ask/ask_decisions.answer.v1.json"),
        since_revision: 1,
        tier: Tier::Core,
        actions: &[],
        offer: include_str!("../../schema/ask/ask_decisions.offer.v1.json"),
    },
    AskSpec {
        name: "ask_time_slot",
        description: "Ask the person to pick a start time.",
        schema: include_str!("../../schema/ask/ask_time_slot.v1.json"),
        answer: include_str!("../../schema/ask/ask_time_slot.answer.v1.json"),
        since_revision: 1,
        tier: Tier::Core,
        actions: &[],
        offer: include_str!("../../schema/ask/ask_time_slot.offer.v1.json"),
    },
    AskSpec {
        name: "ask_period",
        description: "Ask the person to pick a date or a range of dates.",
        schema: include_str!("../../schema/ask/ask_period.v1.json"),
        answer: include_str!("../../schema/ask/ask_period.answer.v1.json"),
        since_revision: 1,
        tier: Tier::Core,
        actions: &[],
        offer: include_str!("../../schema/ask/ask_period.offer.v1.json"),
    },
    AskSpec {
        name: "ask_amount",
        description: "Ask the person for one number within a range.",
        schema: include_str!("../../schema/ask/ask_amount.v1.json"),
        answer: include_str!("../../schema/ask/ask_amount.answer.v1.json"),
        since_revision: 1,
        tier: Tier::Core,
        actions: &[],
        offer: include_str!("../../schema/ask/ask_amount.offer.v1.json"),
    },
    AskSpec {
        name: "ask_review",
        description:
            "Ask the person to approve, edit or reject a draft you wrote before you use it.",
        schema: include_str!("../../schema/ask/ask_review.v1.json"),
        answer: include_str!("../../schema/ask/ask_review.answer.v1.json"),
        since_revision: 1,
        tier: Tier::Found,
        actions: &[],
        offer: include_str!("../../schema/ask/ask_review.v1.json"),
    },
];

/// The ask widget named `name`, if this build knows it.
pub fn ask_spec(name: &str) -> Option<&'static AskSpec> {
    ASK_SPECS.iter().find(|s| s.name == name)
}

/// Each spec's input schema, answer schema and offered schema, read once.
fn schemas() -> &'static [(Value, Value, Value)] {
    static SCHEMAS: OnceLock<Vec<(Value, Value, Value)>> = OnceLock::new();
    SCHEMAS.get_or_init(|| {
        let read =
            |name: &str, text: &str| json::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        ASK_SPECS
            .iter()
            .map(|s| {
                let offer = read(s.name, s.offer);
                (read(s.name, s.schema), read(s.name, s.answer), offer)
            })
            .collect()
    })
}

fn schemas_of(name: &str) -> Option<&'static (Value, Value, Value)> {
    let i = ASK_SPECS.iter().position(|s| s.name == name)?;
    schemas().get(i)
}

impl AskSpec {
    /// The input schema as a value.
    pub fn schema_value(&self) -> Value {
        schemas_of(self.name)
            .map(|s| s.0.clone())
            .unwrap_or_default()
    }

    /// The offered schema as a value.
    pub fn offer_value(&self) -> Value {
        schemas_of(self.name)
            .map(|s| s.2.clone())
            .unwrap_or_default()
    }

    /// The answer schema as a value.
    pub fn answer_value(&self) -> Value {
        schemas_of(self.name)
            .map(|s| s.1.clone())
            .unwrap_or_default()
    }
}

/// The tool for `spec`, as the owning app registers it and the model is
/// offered it, with the short offered schema: kind `client`, no effects, serial, so the person never
/// faces two cards at once.
pub fn ask_tool_spec(spec: &AskSpec) -> ToolSpec {
    ToolSpec {
        name: spec.name.to_owned(),
        description: spec.description.to_owned(),
        input_schema: spec.offer_value(),
        kind: ToolKind::Client,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

/// Why an ask call's input was refused: a readable reason that names the
/// tool, the field and the rule, for the model to correct. It quotes at
/// most [`QUOTE_MAX`](crate::display::QUOTE_MAX) characters of the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskError {
    /// The reason.
    pub reason: String,
}

impl std::fmt::Display for AskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for AskError {}

/// Check an ask call's input against its tool's schema, with the validator
/// display calls use, then the tool's cross-field rules. Pure and
/// deterministic.
pub fn validate(name: &str, input: &Value) -> Result<(), AskError> {
    let Some((input_schema, _, _)) = schemas_of(name) else {
        let quoted = schema::quote(name);
        return Err(AskError {
            reason: format!("There is no ask widget named {quoted}."),
        });
    };
    schema::check(input_schema, input, "")
        .map_err(|e| e.reason)
        .and_then(|()| cross::cross(name, input))
        .map_err(|reason| AskError {
            reason: format!("{name}: {reason}"),
        })
}

/// Check an answer against the tool's answer schema and the envelope every
/// answer shares: `values` when `answered` is true, and otherwise a
/// `reason` and no `values`. The `values` of `ask_time_slot`, `ask_period`
/// and `ask_amount` hold either the typed answer or `text` (the plain
/// card's answer), never neither and never both. For the app that builds answers and for
/// tests; the loop records what the app returns as it is.
pub fn validate_answer(name: &str, answer: &Value) -> Result<(), AskError> {
    let Some((_, answer_schema, _)) = schemas_of(name) else {
        let quoted = schema::quote(name);
        return Err(AskError {
            reason: format!("There is no ask widget named {quoted}."),
        });
    };
    schema::check(answer_schema, answer, "")
        .map_err(|e| e.reason)
        .and_then(|()| cross::envelope(answer))
        .and_then(|()| cross::answer(name, answer))
        .map_err(|reason| AskError {
            reason: format!("{name}: {reason}"),
        })
}

#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod tests;
