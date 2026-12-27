// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A call of a reply made ready before anything runs (`docs/tools.md`):
//! its name matched to an offered tool, its input text read, a
//! `find_tool` call answered or forwarded to the tool it found, and its
//! input coerced to the tool's schema. What the model sent is logged;
//! the call handed on is the one that runs.

use crate::machine::Session;
use crate::*;
use harness_core::kits::runtime::{tool_errors, FIND_TOOL};
use harness_tools::{coerce, find, hint, parse_input, repair_name, InputText, ToolDone};

mod forward;
pub(crate) mod strikes;

/// A call after the checks that need no host.
pub(crate) enum Prepared {
    /// Run it: judge `spec`, hand the host `run`.
    Run {
        logged: ToolCall,
        run: ToolCall,
        spec: ToolSpec,
        notes: Notes,
    },
    /// Answer it at once. `valid`: it counts as a valid call (a search).
    Answered {
        logged: ToolCall,
        done: ToolDone,
        valid: bool,
        notes: Notes,
    },
}

impl Prepared {
    /// The call as the log records it.
    pub(crate) fn logged(&self) -> &ToolCall {
        match self {
            Prepared::Run { logged, .. } | Prepared::Answered { logged, .. } => logged,
        }
    }
}

/// What preparing learned, merged into the result's meta.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Notes {
    pub coerced: Vec<String>,
    pub named: Option<String>,
    pub repaired: Option<&'static str>,
    pub forwarded: Option<String>,
}

impl Notes {
    /// `meta` with the notes added; a tool's meta that is not an object
    /// moves under `tool`.
    pub(crate) fn merge(&self, meta: Option<Value>) -> Option<Value> {
        if *self == Notes::default() {
            return meta;
        }
        let mut out = match meta {
            Some(Value::Object(m)) => m,
            Some(other) => [("tool".to_string(), other)].into_iter().collect(),
            None => Default::default(),
        };
        if !self.coerced.is_empty() {
            let names = self.coerced.iter().map(|n| Value::from(n.as_str()));
            out.insert("coerced".into(), Value::Array(names.collect()));
        }
        let texts = [
            ("named", self.named.as_deref()),
            ("repaired", self.repaired),
            ("forwarded", self.forwarded.as_deref()),
        ];
        for (k, v) in texts {
            if let Some(v) = v {
                out.insert(k.into(), Value::from(v));
            }
        }
        Some(Value::Object(out))
    }
}

/// The text of `tool.cut` for a call to `tool`.
pub(crate) fn cut_text(tool: &str) -> String {
    let mut t = format!(
        "The call to {tool} was cut off before its input ended. Make the call again with a \
         shorter input."
    );
    if tool == "write_file" {
        t.push_str(" Write the file in parts with append.");
    }
    t
}

/// The answer to input text that could not be read, if it could not.
fn unread(tool: &str, read: &InputText) -> Option<ToolDone> {
    match read {
        InputText::Cut => Some(ToolDone::error(tool_errors::CUT, &cut_text(tool))),
        InputText::Bad(q) => Some(ToolDone::error(
            tool_errors::INPUT,
            &format!("The input to {tool} was not valid JSON: {q}"),
        )),
        _ => None,
    }
}

/// A logged call of `tool` with the model's input.
fn record(
    id: &CallId,
    tool: &str,
    spec: Option<&ToolSpec>,
    read: &InputText,
    raw: &str,
) -> ToolCall {
    let (input, input_raw) = match read.input() {
        Some(v) => (v, None),
        None => (Value::Null, Some(raw.to_string())),
    };
    ToolCall {
        call: id.clone(),
        tool: tool.to_string(),
        kind: spec.map_or(ToolKind::Engine, |s| s.kind.clone()),
        input,
        input_raw,
        effects: spec.map(|s| s.effects.clone()).unwrap_or_default(),
        batch: None,
        child: None,
    }
}

/// Whether a tool's input is taken as written: shown widgets and the
/// widget finder are not coerced.
fn as_written(spec: &ToolSpec) -> bool {
    spec.kind == ToolKind::Display || spec.name == crate::widgets::FIND_WIDGET
}

impl Session {
    /// One call of a reply, made ready: name, input text, `find_tool`,
    /// coercion. `reply_cut`: the reply stopped at the output limit.
    pub(crate) fn prepare(&self, id: CallId, tool: &str, text: &str, reply_cut: bool) -> Prepared {
        let offered = self.offered_tools();
        let names: Vec<String> = offered.iter().map(|t| t.name.clone()).collect();
        let mut notes = Notes::default();
        let name = match repair_name(tool, &names) {
            Some(n) => n.to_string(),
            None => {
                let read = parse_input(text, reply_cut);
                let logged = record(&id, tool, None, &read, text);
                let done = self.unknown_tool(tool, &names);
                return Prepared::Answered {
                    logged,
                    done,
                    valid: false,
                    notes,
                };
            }
        };
        if name != tool {
            notes.named = Some(tool.to_string());
        }
        let spec = offered.into_iter().find(|t| t.name == name).expect("named");
        let read = parse_input(text, reply_cut);
        if let InputText::Parsed { repaired, .. } = &read {
            notes.repaired = *repaired;
        }
        let mut logged = record(&id, &name, Some(&spec), &read, text);
        // A widget and an ask answer a bad input their own way.
        let own_way = as_written(&spec) || crate::ask::is_ask(&spec);
        if let Some(done) = unread(&name, &read).filter(|_| !own_way) {
            return Prepared::Answered {
                logged,
                done,
                valid: false,
                notes,
            };
        }
        let (spec, input) = match spec.name == FIND_TOOL && spec.kind == ToolKind::Engine {
            true => match self.forward(&logged.input, reply_cut) {
                Ok((found, input)) => {
                    notes.forwarded = Some(found.name.clone());
                    logged.kind = found.kind.clone();
                    logged.effects = found.effects.clone();
                    (found, input)
                }
                Err(refused) => {
                    let (done, valid) = *refused;
                    return Prepared::Answered {
                        logged,
                        done,
                        valid,
                        notes,
                    };
                }
            },
            false => (spec, logged.input.clone()),
        };
        let input = match as_written(&spec) {
            true => input,
            false => {
                let (input, changed) = coerce(&spec, &input);
                notes.coerced = changed;
                input
            }
        };
        let run = ToolCall {
            tool: spec.name.clone(),
            input,
            ..logged.clone()
        };
        Prepared::Run {
            logged,
            run,
            spec,
            notes,
        }
    }

    /// The answer to a call of a tool that is not offered.
    fn unknown_tool(&self, tool: &str, offered: &[String]) -> ToolDone {
        let mut msg = format!("There is no tool named {tool}.");
        let near = hint(tool, offered);
        if !near.is_empty() {
            msg.push_str(&format!(" Did you mean {}?", near.join(", ")));
        }
        let findable: Vec<String> = self.cfg.findable.iter().map(|t| t.name.clone()).collect();
        if let Some(found) = repair_name(tool, &findable) {
            msg.push_str(&format!(" Use find_tool with use \"{found}\"."));
        }
        ToolDone::error(tool_errors::UNKNOWN, &msg)
    }

    /// The repeat signature of a logged call: of the call that ran, its
    /// tool found and its input coerced, as when it was made.
    pub(crate) fn run_signature(&self, logged: &ToolCall) -> u64 {
        let text = match &logged.input_raw {
            Some(raw) => raw.clone(),
            None => logged.input.to_json(),
        };
        match self.prepare(logged.call.clone(), &logged.tool, &text, false) {
            Prepared::Run { run, .. } => crate::repeat::call_signature(&run),
            Prepared::Answered { .. } => crate::repeat::call_signature(logged),
        }
    }

    /// The answer to `find_tool { query }`.
    pub(crate) fn search(&self, query: &str) -> ToolDone {
        ToolDone::ok(find::search(&self.cfg.findable, query))
    }
}
