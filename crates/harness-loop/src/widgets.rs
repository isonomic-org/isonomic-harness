// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tools a step offers, and the widget tier (`docs/components.md`).
//!
//! Widgets of the tier (a preset's `[display] found` and `[ask] found`,
//! narrowed by the app's components, under the gate display tools use)
//! are not offered on every step. The model asks for one with
//! [`FIND_WIDGET`]; from the next step that one widget is offered too,
//! for the rest of the turn, until the model finds another in its place.
//! What is found is read from the turn's log, so a resumed session offers
//! the same tools. An ask of the tier is offered only if the app
//! registered it.

use crate::machine::Session;
use crate::*;
use harness_core::components::{self, TurnLimits};
use harness_core::{ask, display};
use harness_tools::ToolDone;

/// The tool the model calls to find a widget of the tier.
pub const FIND_WIDGET: &str = "find_widget";
/// The error code of a `find_widget` call for a widget it cannot find.
pub const WIDGET_UNKNOWN: &str = "widget.unknown";
/// The most bytes one widget of the tier may take as offered (its tool
/// spec as JSON): the tier's own allowance, apart from the kit specs'.
pub const WIDGET_BYTES: usize = 2048;

impl Config {
    /// The widgets of the tier this session may find: the preset's
    /// `found` lists, narrowed by the app's components, when the model
    /// calls tools and is capable; an ask only if the app registered it.
    pub fn found_widgets(&self) -> Vec<String> {
        let model = &self.preset.model.id;
        let capable = self.calls_tools && display::display_capable(self.profile.as_ref(), model);
        if !capable {
            return Vec::new();
        }
        let set = self.components.as_ref();
        let mut out = Vec::new();
        if self.preset.display.enabled {
            let app = set.map(|c| c.show.as_slice());
            out.extend(components::offered(&self.preset.display.found, app));
        }
        if self.preset.ask.enabled {
            let app = set.map(|c| c.ask.as_slice());
            let asks = components::offered(&self.preset.ask.found, app);
            out.extend(
                asks.into_iter()
                    .filter(|n| self.asks.iter().any(|a| &a.name == n)),
            );
        }
        out.retain(|n| !self.tools.iter().any(|t| &t.name == n));
        out
    }

    /// The per-turn limits: the harness's, tightened by the preset's.
    pub fn turn_limits(&self) -> TurnLimits {
        let p = &self.preset;
        TurnLimits::tightened(p.display.max_per_turn, p.ask.max_per_turn)
    }
}

/// The `find_widget` tool, for these widgets.
fn find_spec(found: &[String]) -> ToolSpec {
    let names = Value::Array(found.iter().map(|n| Value::from(n.as_str())).collect());
    let name = Value::object([("type", Value::from("string")), ("enum", names)]);
    let schema = Value::object([
        ("type", Value::from("object")),
        ("additionalProperties", Value::Bool(false)),
        ("required", Value::Array(vec![Value::from("name")])),
        ("properties", Value::object([("name", name)])),
    ]);
    ToolSpec {
        name: FIND_WIDGET.into(),
        description: "Make one more component available for the rest of this turn, in place of \
                      any found before. Use only when the components offered do not fit."
            .into(),
        input_schema: schema,
        kind: ToolKind::Engine,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

impl Session {
    /// The tools the next step offers: the configured ones, then
    /// `find_widget` and the widget found in this turn, if any.
    pub(crate) fn offered_tools(&self) -> Vec<ToolSpec> {
        let mut tools = self.cfg.tools.clone();
        let found = self.cfg.found_widgets();
        if found.is_empty() || tools.iter().any(|t| t.name == FIND_WIDGET) {
            return tools;
        }
        tools.push(find_spec(&found));
        let active = self.found_in_turn().filter(|n| found.contains(n));
        if let Some(spec) = active.and_then(|n| self.widget_spec(&n)) {
            tools.push(spec);
        }
        tools
    }

    /// The tool for a widget of the tier: its display spec, or the ask the
    /// app registered.
    fn widget_spec(&self, name: &str) -> Option<ToolSpec> {
        if let Some(d) = display::display_spec(name) {
            return Some(d.tool_spec());
        }
        ask::ask_spec(name)?;
        self.cfg.asks.iter().find(|a| a.name == name).cloned()
    }

    /// The widget the last successful `find_widget` call of this turn found.
    fn found_in_turn(&self) -> Option<String> {
        let mut asked: Vec<(CallId, String)> = Vec::new();
        let start = self
            .events
            .iter()
            .rposition(|e| matches!(e.event, Event::TurnStart(_)))?;
        let mut found = None;
        for e in &self.events[start..] {
            match &e.event {
                Event::ToolCall(c) if c.tool == FIND_WIDGET => {
                    let name = c.input.get("name").and_then(Value::as_str);
                    asked.push((c.call.clone(), name.unwrap_or_default().to_owned()));
                }
                Event::ToolResult(r) if r.outcome == ToolOutcome::Ok => {
                    if let Some((_, n)) = asked.iter().find(|(c, _)| *c == r.call) {
                        found = Some(n.clone());
                    }
                }
                _ => {}
            }
        }
        found
    }

    /// A `find_widget` call: the widget is offered from the next step.
    pub(crate) fn find_widget_call(&mut self, id: &CallId, rec: &ToolCall) {
        let found = self.cfg.found_widgets();
        let name = rec.input.get("name").and_then(Value::as_str).unwrap_or("");
        let done = match found.iter().any(|n| n == name) {
            true => ToolDone::ok(format!(
                "{name} is available now: call it in your next step."
            )),
            false => {
                let quoted: String = name.chars().take(40).collect();
                let msg = format!(
                    "There is no component \"{quoted}\" to find. One of: {}.",
                    found.join(", ")
                );
                ToolDone::error(WIDGET_UNKNOWN, &msg)
            }
        };
        self.finish(id, done, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_widget_of_the_tier_fits_its_allowance() {
        let tier = display::DISPLAY_SPECS
            .iter()
            .filter(|d| d.tier == display::Tier::Found)
            .map(|d| d.tool_spec());
        let asks = ask::ASK_SPECS
            .iter()
            .filter(|a| a.tier == display::Tier::Found)
            .map(ask::ask_tool_spec);
        for spec in tier.chain(asks) {
            let bytes = serde_json::to_vec(&spec).unwrap().len();
            assert!(bytes <= WIDGET_BYTES, "{}: {bytes} bytes", spec.name);
        }
    }
}
