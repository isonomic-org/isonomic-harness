// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A step whose calls all end as they are dispatched runs them in a loop:
//! the stack does not grow with the number of calls.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;

struct NoLookups;
impl Interceptor for NoLookups {
    fn pre_tool(&mut self, call: &ToolCall) -> Link {
        match call.tool.as_str() {
            "lookup" => Link::Deny("Lookups are off in this workspace.".into()),
            _ => Link::Pass,
        }
    }
}

/// Thousands of serial calls, each its own batch: the most a step runs
/// end at once (no such tool, input that is not JSON, denied by a
/// pre_tool link) and the rest are refused. A loop that started the next
/// batch from inside the one before would need a stack frame per call and
/// overflow the small stack this runs on.
#[test]
fn calls_that_end_at_once_do_not_grow_the_stack() {
    const CALLS: usize = 5_000;
    let run = || {
        let mut p = preset("test");
        p.policy.max_calls_per_step = MAX_STEP_CALLS as u32;
        let tools = vec![spec("lookup", ToolKind::Engine, &[], Concurrency::Serial)];
        let mut cfg = Config::new(p, None, tools);
        // The driver's clock moves 100 ms per input, one per call here.
        cfg.limits.wall_ms = None;
        let mut d = Driver::with(cfg);
        d.s.add_link(Box::new(NoLookups));
        d.user("Look everything up.");
        let kinds = [
            ("no_such_tool", "{}"),
            ("lookup", "{not json}"),
            ("lookup", "{}"),
        ];
        let calls: Vec<(&str, &str)> = (0..CALLS).map(|n| kinds[n % kinds.len()]).collect();
        d.call_tools(&calls);
        let results: Vec<ToolResult> = d
            .own()
            .iter()
            .filter_map(|e| match &e.event {
                Event::ToolResult(r) => Some(r.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(results.len(), CALLS);
        let code = |r: &ToolResult| r.error.as_ref().map(|e| e.code.clone());
        for (n, r) in results[..MAX_STEP_CALLS].iter().enumerate() {
            match n % kinds.len() {
                0 => assert_eq!(code(r).as_deref(), Some("tool.unknown")),
                1 => assert_eq!(code(r).as_deref(), Some("tool.input")),
                _ => assert_eq!(r.outcome, ToolOutcome::Denied),
            }
        }
        let rest = &results[MAX_STEP_CALLS..];
        assert!(rest
            .iter()
            .all(|r| code(r).as_deref() == Some("tool.too_many")));
        assert!(d.runs.is_empty());
        // The step ended and the model was asked again.
        assert_eq!(d.requests.len(), 2);
        d.reply("None of those could run.");
        d.check();
    };
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
