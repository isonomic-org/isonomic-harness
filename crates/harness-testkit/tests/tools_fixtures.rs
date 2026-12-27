// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tools fixtures: what each model request rebuilt from their logs
//! carries.

use harness_core::*;
use harness_log::history::request_for;
use harness_log::ModelRequest;
use harness_testkit::fixtures::{self, Fixture};

/// Every model request of a fixture, rebuilt from its log, in step order.
fn requests(f: &Fixture) -> Vec<ModelRequest> {
    let steps = f.events.iter().filter_map(|e| match e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    steps
        .map(|s| request_for(&f.events, &s).expect("the request rebuilds"))
        .collect()
}

fn text_of(r: &ModelRequest) -> String {
    String::from_utf8(r.bytes()).expect("requests are text")
}

// T-TLS-01-3
#[test]
fn tool_meta_is_never_in_a_model_request() {
    let f = fixtures::tools_contract();
    let meta = f.events.iter().find_map(|e| match &e.event {
        Event::ToolResult(r) => r.meta.clone(),
        _ => None,
    });
    assert_eq!(
        meta.and_then(|m| m.get("exit_code").cloned()),
        Some(Value::from(3u64))
    );
    let all = requests(&f);
    assert_eq!(all.len(), 2);
    assert_eq!(requests(&f), all, "a request rebuilds to the same bytes");
    for r in &all {
        assert!(!text_of(r).contains("exit_code"), "{}", text_of(r));
    }
    assert!(text_of(&all[1]).contains("Exit code 3."));
}

// T-TLS-07-4
#[test]
fn coerced_call_keeps_the_models_input_in_history() {
    let f = fixtures::tools_coerce();
    let metas: Vec<Value> = f
        .events
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => r.meta.clone(),
            _ => None,
        })
        .collect();
    let lines = Value::Array(vec![Value::from("lines")]);
    assert_eq!(metas[0].get("coerced"), Some(&lines));
    assert_eq!(metas[1].get("named"), Some(&Value::from("ReadFile")));
    let all = requests(&f);
    assert_eq!(all.len(), 3);
    assert!(!text_of(&all[0]).contains("\"lines\":\"5\""));
    assert!(
        text_of(&all[1]).contains("\"lines\":\"5\""),
        "{}",
        text_of(&all[1])
    );
    assert!(!text_of(&all[2]).contains("ReadFile"));
}

// T-TLS-18-4
#[test]
fn tools_find_fixture_keeps_one_tool_list() {
    let f = fixtures::tools_find();
    let lists: Vec<Vec<String>> = f
        .events
        .iter()
        .filter_map(|e| match &e.event {
            Event::StepStart(s) => s.tools.as_ref(),
            _ => None,
        })
        .map(|t| t.iter().map(|t| t.name.clone()).collect())
        .collect();
    let shown = [
        "list_dir",
        "read_file",
        "run_command",
        "search_files",
        "find_tool",
    ];
    assert_eq!(lists, vec![shown.map(String::from).to_vec()]);
    let all = requests(&f);
    assert_eq!(all.len(), 5);
    let line = "More tools through find_tool: write_file, edit_file, move_path, trash_path, \
                undo_change, process_read, process_stop, process_write.";
    for r in &all {
        let names: Vec<&str> = r.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, shown);
        assert!(r.system.ends_with(line), "{}", r.system);
    }
    let forwarded: Vec<Value> = f
        .events
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => r.meta.as_ref()?.get("forwarded").cloned(),
            _ => None,
        })
        .collect();
    assert_eq!(
        forwarded,
        vec![Value::from("write_file"), Value::from("edit_file")]
    );
}
