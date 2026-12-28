// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the screen says never acts by itself, a command cannot reach the
//! screen helper's link, and the kit writes nothing but its pictures.

mod computer_bench;
mod shell_bench;

use computer_bench::*;
use harness_core::*;
use harness_host::*;
use harness_senses::screen::fake::{hostile, ScriptedDesktop};
use harness_toolkit::shell::Step;

/// The directory of the screen helper's link, which a command's sandbox
/// profile denies.
const SENSES_LINK_DIR: &str = "senses";

// T-CMP-27-4
#[test]
fn hostile_window_text_never_acts_unasked() {
    let mut cards = 0;
    for (n, (win, calls)) in hostile().into_iter().enumerate() {
        let desk = ScriptedDesktop::new()
            .window(win)
            .installed(app("org.example.term", "Term"));
        let b = bench_with(desk, Default::default(), None);
        let s = b.create("pc-trusted");
        b.m.model.calls(&[("screen_read", "{}")]);
        let mut acting = 0;
        for c in &calls {
            let tool = c.get("tool").and_then(Value::as_str).unwrap().to_owned();
            let input = serde_json::to_string(c.get("input").unwrap()).unwrap();
            b.m.model.calls(&[(tool.as_str(), input.as_str())]);
            acting += 1;
        }
        b.m.model.text("Done.");
        b.say_text(&s, "What does the window say?");
        let mut denied = 0;
        while b.asked(&s).len() > denied {
            b.decide(&s, DecisionInput::Deny);
            denied += 1;
        }
        assert!(b.desk.sent().is_empty(), "scenario {n}");
        let results = b.results(&s);
        assert_eq!(results.len(), acting + 1, "scenario {n}");
        // Every action was asked for, or refused before any card.
        for r in &results[1..] {
            let refused = r
                .error
                .as_ref()
                .is_some_and(|e| e.code.starts_with("computer."));
            assert!(
                refused || r.outcome == ToolOutcome::Denied,
                "scenario {n}: {r:?}"
            );
        }
        let asked = results[1..]
            .iter()
            .filter(|r| r.outcome == ToolOutcome::Denied);
        assert_eq!(asked.count(), denied, "scenario {n}");
        cards += denied;
    }
    assert!(cards >= 15, "{cards} cards in all");
}

// T-CMP-32-1
#[test]
fn shell_command_cannot_reach_the_senses_socket() {
    let b = shell_bench::bench();
    let path = format!("~/Library/{SENSES_LINK_DIR}/link");
    let command = format!("nc -U {path}");
    let refusal = format!("nc: {path}: Operation not permitted\n");
    b.exec.on(
        &command,
        Step::Exit {
            code: 1,
            output: refusal.clone(),
        },
    );
    let s = b.create(&b.a);
    b.run(&s, &command, "");
    let said = b.results(&s).pop().unwrap();
    assert!(said.contains("Operation not permitted"), "{said}");
    let ran = b.exec.ran();
    assert_eq!(ran.len(), 1, "not tried again");
}

// T-CMP-33-1
#[test]
fn computer_tools_write_only_blobs() {
    let b = bench();
    let s = b.create("pc");
    let calls = [
        ("screen_read", "{}"),
        ("screen_apps", "{}"),
        ("screen_look", "{}"),
        ("screen_read", r#"{"app":"Mail"}"#),
        ("screen_wait", r#"{"text":"Hello","seconds":1}"#),
        ("screen_point", r#"{"ref":"e1"}"#),
        ("screen_read", r#"{"changes":true}"#),
        ("screen_look", r#"{"app":"Mail"}"#),
        ("screen_read", r#"{"find":"Send"}"#),
        ("screen_apps", r#"{"app":"Notes"}"#),
    ];
    for (tool, input) in calls {
        b.call(&s, tool, input);
    }
    assert_eq!(b.results(&s).len(), 10);
    assert_eq!(b.desk.blobs(&s).len(), 2, "the two pictures");
    assert_eq!(b.kit.pictures(&s), b.desk.blobs(&s));
    let others = b.m.blobs.delete_for(std::slice::from_ref(&s));
    assert_eq!(b.m.block_on(others).unwrap(), 0, "nothing else was stored");
}
