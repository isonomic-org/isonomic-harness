// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a loaded log says about processes: the ones it left running,
//! which are gone after a restart, and the ones the person stopped.

use harness_core::*;
use std::collections::BTreeMap;

fn meta_str<'a>(r: &'a ToolResult, key: &str) -> Option<&'a str> {
    r.meta.as_ref()?.get(key)?.as_str()
}

fn ended(r: &ToolResult) -> bool {
    let meta = r.meta.as_ref();
    matches!(meta.and_then(|m| m.get("ended")), Some(Value::Bool(true)))
}

/// The processes a log left open: named as running by a result and not
/// reported ended by a later result or event. In order of first naming.
pub fn open_processes(events: &[SessionEvent]) -> Vec<String> {
    let mut tools: BTreeMap<&CallId, &str> = BTreeMap::new();
    let mut open: Vec<String> = Vec::new();
    for e in events {
        match &e.event {
            Event::ToolCall(c) => {
                tools.insert(&c.call, c.tool.as_str());
            }
            Event::ToolResult(r) => {
                let Some(id) = meta_str(r, "process") else {
                    continue;
                };
                let tool = tools.get(&r.call).copied().unwrap_or("");
                let gone = match tool {
                    "run_command" => ended(r),
                    "process_read" | "process_write" => ended(r),
                    "process_stop" => r.outcome == ToolOutcome::Ok,
                    _ => false,
                };
                if gone {
                    open.retain(|p| p != id);
                } else if tool == "run_command" && !open.iter().any(|p| p == id) {
                    open.push(id.to_owned());
                }
            }
            Event::ProcessEnded(p) => open.retain(|o| *o != p.process),
            Event::ProcessStopped(p) => open.retain(|o| *o != p.process),
            _ => {}
        }
    }
    open
}

/// The processes the log says the person stopped.
pub fn stopped_by_person(events: &[SessionEvent]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in events {
        if let Event::ProcessStopped(p) = &e.event {
            if !out.contains(&p.process) {
                out.push(p.process.clone());
            }
        }
    }
    out
}
