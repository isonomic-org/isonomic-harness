// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The to-do list and the plan of a session, as pure functions of its log.
//!
//! "Successful" means a `tool.result` with outcome `ok` whose `tool.call`
//! names `todo` or `plan`; the input is the call's `input`. Events of other
//! sessions in the slice (a fork's parent prefix) count, so a fork copies
//! the state.

use crate::{
    CallId, Concurrency, Event, Number, Purpose, SessionEvent, StepId, SystemOrigin, ToolKind,
    ToolOutcome, ToolSpec, Value,
};
use std::collections::{BTreeMap, BTreeSet};

/// The most items a to-do list holds.
pub const TODO_MAX_ITEMS: usize = 50;
/// The most characters of one item or one plan step, after trimming.
pub const ITEM_MAX_CHARS: usize = 200;
/// The most steps a plan holds.
pub const PLAN_MAX_STEPS: usize = 20;
/// The most characters of the open-items block, on any profile.
pub const OPEN_ITEMS_MAX_CHARS: usize = 1000;
/// The line that ends a cut open-items block.
pub const MORE_ITEMS: &str = "(more items: call todo list)";
/// Reply steps without a list call after which the list is called stale.
pub const STALE_STEPS: u32 = 12;
/// The first line of the stale list notice; the loop re-exports it.
pub const STALE_LIST: &str = "Your to-do list has not changed for a while. Update it or go on.";

const TODO_TEXT: &str =
    "Keep a to-do list. Actions: add, start, done, undo, remove, list. item is the text or its number.";
const TODO_SCHEMA: &str = r#"{"type":"object","properties":{"action":{"type":"string","description":"add, start, done, undo, remove, list"},"item":{"type":"string","description":"The item's text or its number"}},"required":["action"]}"#;
const PLAN_TEXT: &str =
    "Record or replace the plan for a task with several steps. current is the step underway.";
const PLAN_SCHEMA: &str = r#"{"type":"object","properties":{"steps":{"type":"array","items":{"type":"string"},"description":"Short steps in order, at most 20"},"current":{"type":"integer","description":"The step underway, from 1"}},"required":["steps"]}"#;

/// An engine tool with no effects and no scope, serial, its input schema
/// given as JSON text.
pub(crate) fn plain_engine(name: &str, description: &str, schema: &str) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: description.into(),
        input_schema: Value::parse_json(schema).unwrap_or_default(),
        kind: ToolKind::Engine,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

/// The spec of `todo` (kind engine, no effects, serial, no scope).
pub fn todo_spec() -> ToolSpec {
    plain_engine("todo", TODO_TEXT, TODO_SCHEMA)
}

/// The spec of `plan` (kind engine, no effects, serial, no scope).
pub fn plan_spec() -> ToolSpec {
    plain_engine("plan", PLAN_TEXT, PLAN_SCHEMA)
}

/// Where one to-do item stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemState {
    /// Not started.
    Open,
    /// The one item being worked on.
    Underway,
    /// Checked off.
    Done,
}

/// One to-do item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoItem {
    /// Its text, trimmed, at most [`ITEM_MAX_CHARS`] characters.
    pub text: String,
    /// Where it stands.
    pub state: ItemState,
}

/// The recorded plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanState {
    /// The steps in order, 1 to [`PLAN_MAX_STEPS`].
    pub steps: Vec<String>,
    /// The step underway, counted from 1.
    pub current: Option<usize>,
}

/// The inputs of the successful calls of `tool`, in log order.
pub(crate) fn ok_inputs<'a>(events: &'a [SessionEvent], tool: &str) -> Vec<&'a Value> {
    let mut open: BTreeMap<&CallId, &Value> = BTreeMap::new();
    let mut out = Vec::new();
    for e in events {
        match &e.event {
            Event::ToolCall(c) if c.tool == tool => {
                open.insert(&c.call, &c.input);
            }
            Event::ToolResult(r) => {
                if let Some(input) = open.remove(&r.call) {
                    if r.outcome == ToolOutcome::Ok {
                        out.push(input);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn find(items: &[TodoItem], key: &str) -> Option<usize> {
    if let Ok(n) = key.parse::<usize>() {
        if (1..=items.len()).contains(&n) {
            return Some(n - 1);
        }
    }
    let key = key.to_lowercase();
    items.iter().position(|i| i.text.to_lowercase() == key)
}

/// Apply one `todo` call to the list. `Ok` is the result text for the
/// model; `Err` is the `tool.input` message and leaves the list unchanged.
pub fn todo_apply(items: &mut Vec<TodoItem>, input: &Value) -> Result<String, String> {
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("list");
    let action = action.trim();
    let item = match input.get("item") {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(Number::Unsigned(n))) => n.to_string(),
        _ => String::new(),
    };
    let named = |verb: &str| {
        if item.is_empty() {
            Err(format!("todo needs an `item` for {verb}."))
        } else {
            Ok(())
        }
    };
    match action {
        "add" => {
            named("add")?;
            if item.chars().count() > ITEM_MAX_CHARS {
                return Err(format!("An item is at most {ITEM_MAX_CHARS} characters."));
            }
            if items.len() >= TODO_MAX_ITEMS {
                return Err(format!(
                    "The list is full ({TODO_MAX_ITEMS} items). Remove one first."
                ));
            }
            items.push(TodoItem {
                text: item,
                state: ItemState::Open,
            });
            Ok("Added.".into())
        }
        "start" | "done" | "check" | "undo" | "remove" => {
            let verb = if action == "check" { "done" } else { action };
            named(verb)?;
            let i = find(items, &item).ok_or_else(|| format!("No item \"{item}\" on the list."))?;
            Ok(match verb {
                "start" => {
                    for it in items.iter_mut() {
                        if it.state == ItemState::Underway {
                            it.state = ItemState::Open;
                        }
                    }
                    items[i].state = ItemState::Underway;
                    "Started."
                }
                "done" => {
                    items[i].state = ItemState::Done;
                    "Checked off."
                }
                "undo" => {
                    items[i].state = ItemState::Open;
                    "Marked not done."
                }
                _ => {
                    items.remove(i);
                    "Removed."
                }
            }
            .into())
        }
        "list" => Ok(render_todo(items)),
        other => Err(format!(
            "Unknown todo action \"{other}\"; use add, start, done, undo, remove or list."
        )),
    }
}

/// The list after every successful `todo` call of this session's log.
pub fn todo_state(events: &[SessionEvent]) -> Vec<TodoItem> {
    let mut items = Vec::new();
    for input in ok_inputs(events, "todo") {
        let _ = todo_apply(&mut items, input);
    }
    items
}

/// Read one `plan` call. `Err` is the `tool.input` message.
pub fn plan_parse(input: &Value) -> Result<PlanState, String> {
    let need = || "plan needs `steps`.".to_owned();
    let Some(Value::Array(raw)) = input.get("steps") else {
        return Err(need());
    };
    let steps: Vec<String> = raw
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if steps.is_empty() {
        return Err(need());
    }
    if steps.len() > PLAN_MAX_STEPS {
        return Err(format!("A plan holds at most {PLAN_MAX_STEPS} steps."));
    }
    if steps.iter().any(|s| s.chars().count() > ITEM_MAX_CHARS) {
        return Err(format!("A step is at most {ITEM_MAX_CHARS} characters."));
    }
    let range = || format!("`current` must be between 1 and {}.", steps.len());
    let current = match input.get("current") {
        None | Some(Value::Null) => None,
        Some(Value::Number(Number::Unsigned(n))) if (1..=steps.len() as u64).contains(n) => {
            Some(*n as usize)
        }
        Some(_) => return Err(range()),
    };
    Ok(PlanState { steps, current })
}

/// The plan of the last successful `plan` call of this session's log.
pub fn plan_state(events: &[SessionEvent]) -> Option<PlanState> {
    let inputs = ok_inputs(events, "plan");
    inputs.into_iter().rev().find_map(|i| plan_parse(i).ok())
}

fn todo_line(n: usize, item: &TodoItem) -> String {
    let mark = match item.state {
        ItemState::Open => ' ',
        ItemState::Underway => '>',
        ItemState::Done => 'x',
    };
    format!("{n}. [{mark}] {}", item.text)
}

/// The list as the model and the person read it, one line per item.
pub fn render_todo(items: &[TodoItem]) -> String {
    if items.is_empty() {
        return "The list is empty.".into();
    }
    let lines: Vec<String> = (items.iter().enumerate())
        .map(|(i, it)| todo_line(i + 1, it))
        .collect();
    lines.join("\n")
}

/// The plan, one line per step, the current one marked.
pub fn render_plan(plan: &PlanState) -> String {
    let lines: Vec<String> = (plan.steps.iter().enumerate())
        .map(|(i, s)| {
            let mark = if plan.current == Some(i + 1) {
                "→"
            } else {
                " "
            };
            format!("{mark} {}. {s}", i + 1)
        })
        .collect();
    lines.join("\n")
}

/// The block of open and underway items and the current plan step, at most
/// `max_chars` characters, or `None` when nothing is open.
pub fn open_items(events: &[SessionEvent], max_chars: usize) -> Option<String> {
    let mut lines: Vec<String> = (todo_state(events).iter().enumerate())
        .filter(|(_, it)| it.state != ItemState::Done)
        .map(|(i, it)| todo_line(i + 1, it))
        .collect();
    if let Some(plan) = plan_state(events) {
        if let Some(c) = plan.current {
            let n = plan.steps.len();
            lines.push(format!("Plan step {c} of {n}: {}", plan.steps[c - 1]));
        }
    }
    if lines.is_empty() {
        return None;
    }
    fit(&lines, max_chars)
}

/// Whole lines while they fit, then [`MORE_ITEMS`] when one does not.
fn fit(lines: &[String], max: usize) -> Option<String> {
    let len =
        |l: &[&str]| l.iter().map(|s| s.chars().count()).sum::<usize>() + l.len().saturating_sub(1);
    let mut out: Vec<&str> = Vec::new();
    for line in lines {
        out.push(line);
        if len(&out) > max {
            out.pop();
            out.push(MORE_ITEMS);
            while len(&out) > max && out.len() > 1 {
                out.remove(out.len() - 2);
            }
            break;
        }
    }
    (len(&out) <= max && !out.is_empty()).then(|| out.join("\n"))
}

/// Reply steps since the last successful `todo` or `plan` call, or since
/// the last stale notice, whichever is later.
pub fn steps_since_list_call(events: &[SessionEvent]) -> u32 {
    let mut reply: BTreeSet<&StepId> = BTreeSet::new();
    let mut lists: BTreeSet<&CallId> = BTreeSet::new();
    let mut count = 0;
    for e in events {
        match &e.event {
            Event::StepStart(s) if s.purpose == Purpose::Reply => {
                reply.extend(e.step.as_ref());
            }
            Event::StepEnd(_) if e.step.as_ref().is_some_and(|s| reply.contains(s)) => count += 1,
            Event::ToolCall(c) if c.tool == "todo" || c.tool == "plan" => {
                lists.insert(&c.call);
            }
            Event::ToolResult(r) if r.outcome == ToolOutcome::Ok && lists.contains(&r.call) => {
                count = 0
            }
            Event::System(s)
                if s.origin == SystemOrigin::Notice && s.text.starts_with(STALE_LIST) =>
            {
                count = 0
            }
            _ => {}
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_cut_block_ends_with_the_more_line_within_the_limit() {
        let l = lines(&[
            "1. [ ] aaaaaaaaaa",
            "2. [ ] bbbbbbbbbb",
            "3. [ ] cccccccccc",
        ]);
        let all = fit(&l, 1000).unwrap();
        assert_eq!(all.lines().count(), 3);
        let cut = fit(&l, 50).unwrap();
        assert!(
            cut.ends_with(MORE_ITEMS) && cut.chars().count() <= 50,
            "{cut}"
        );
        assert_eq!(fit(&l, 0), None);
    }
}
