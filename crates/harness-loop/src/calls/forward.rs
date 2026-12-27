// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `find_tool`: a query answered from the findable tools, and `use` with
//! `input` forwarded to the tool it names, which then runs as if called
//! directly. The tool list never changes.

use super::unread;
use crate::machine::Session;
use crate::*;
use harness_core::kits::runtime::tool_errors;
use harness_tools::{parse_input, ToolDone};

/// A failed `find_tool` call: its answer, and whether it counts as a
/// valid call (a search does).
type Refused = Box<(ToolDone, bool)>;

impl Session {
    /// The found tool and its input, or the answer to the call.
    pub(super) fn forward(
        &self,
        input: &Value,
        reply_cut: bool,
    ) -> Result<(ToolSpec, Value), Refused> {
        let field = |k: &str| input.get(k);
        let refuse = |code: &str, msg: &str| Err(Box::new((ToolDone::error(code, msg), false)));
        let Some(name) = field("use").and_then(Value::as_str) else {
            return match field("query").and_then(Value::as_str) {
                Some(q) => Err(Box::new((self.search(q), true))),
                None => refuse(tool_errors::INPUT, "find_tool needs query or use."),
            };
        };
        if self.cfg.tools.iter().any(|t| t.name == name) {
            let msg = format!("{name} is already one of your tools; call it directly.");
            return refuse(tool_errors::TOOLS_UNKNOWN, &msg);
        }
        let Some(found) = self.cfg.findable.iter().find(|t| t.name == name) else {
            let msg = format!("There is no tool named {name} to find. Search with query.");
            return refuse(tool_errors::TOOLS_UNKNOWN, &msg);
        };
        let given = match field("input") {
            None | Some(Value::Null) => Value::Object(Default::default()),
            Some(Value::String(text)) => {
                let read = parse_input(text, reply_cut);
                if let Some(done) = unread(name, &read) {
                    return Err(Box::new((done, false)));
                }
                read.input().unwrap_or_default()
            }
            Some(other) => other.clone(),
        };
        Ok((found.clone(), given))
    }
}
