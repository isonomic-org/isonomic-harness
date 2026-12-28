// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A resumed session rebuilds the turn's latch and action count from the
//! log as the live session had them, after a batch that stopped part way.

mod support;

use harness_core::kits::computer_errors::{INTERRUPTED, STALE_REF};
use harness_core::*;
use harness_senses::screen::fake::{Effect, ScriptedDesktop};
use harness_senses::screen::{ComputerSettings, ScreenAction};
use harness_tools::{Kit, ToolDone};
use support::*;

/// A bed that logs each call it runs, as the loop would.
struct Logged {
    bed: Bed,
    log: Vec<SessionEvent>,
}

impl Logged {
    fn new(bed: Bed) -> Self {
        Self {
            bed,
            log: Vec::new(),
        }
    }

    fn run(&mut self, tool: &str, input: Value) -> ToolDone {
        let done = self.bed.run(tool, input.clone());
        let call = self.bed.cx(false).call;
        let at = self.log.len() as u64;
        let session = self.bed.session.clone();
        let event = |seq, event| SessionEvent {
            session: session.clone(),
            seq,
            at: 0,
            turn: None,
            step: None,
            event,
        };
        let asked = Event::ToolCall(ToolCall {
            call: call.clone(),
            tool: tool.into(),
            kind: ToolKind::Engine,
            input,
            input_raw: None,
            effects: Vec::new(),
            batch: None,
            child: None,
        });
        self.log.push(event(at + 1, asked));
        let result = Event::ToolResult(ToolResult {
            call,
            outcome: done.outcome.clone(),
            content: done.content.clone(),
            error: done.error.clone(),
            truncated: None,
            duration_ms: None,
            display: None,
            meta: done.meta.clone(),
        });
        self.log.push(event(at + 2, result));
        done
    }

    /// A new kit over `desk`, opened over this log.
    fn resumed(&self, desk: ScriptedDesktop, settings: ComputerSettings) -> Bed {
        let b = bed_with(desk, settings);
        b.kit.open(&b.session, None, &self.log);
        b
    }
}

fn steps(text: &str) -> Value {
    input(&[("steps", s(text))])
}

fn click() -> Value {
    input(&[("action", s("click")), ("ref", s("e1"))])
}

#[test]
fn resume_keeps_the_latch_of_a_partly_run_batch() {
    let mut live = Logged::new(bed(scene().interrupt_at(3)));
    live.run("screen_read", input(&[]));
    let done = live.run("screen_steps", steps("click e1\ntype e2 Eggs"));
    assert!(done.error.is_none(), "step 1 ran");
    assert_eq!(meta(&done, "failed_code"), Some(&Value::from(INTERRUPTED)));
    assert_eq!(meta(&done, "ran"), Some(&Value::from(2_u64)));
    let latched = |b: &Bed| b.ask("screen_act", click()).err().and_then(|d| d.error);
    let code = |b: &Bed| latched(b).map(|e| e.code);
    assert_eq!(code(&live.bed).as_deref(), Some(INTERRUPTED), "live");
    let again = live.resumed(scene(), ComputerSettings::default());
    again.run("screen_read", input(&[]));
    assert_eq!(code(&again).as_deref(), Some(INTERRUPTED), "resumed");
    // A message of the person in the log clears it.
    let mut heard = live.log.clone();
    let said = Event::User(User {
        content: vec![Block::text("Go on.")],
    });
    heard.push(SessionEvent {
        event: said,
        ..heard[0].clone()
    });
    let fresh = bed(scene());
    fresh.kit.open(&fresh.session, None, &heard);
    fresh.run("screen_read", input(&[]));
    assert!(code(&fresh).is_none(), "cleared");
}

#[test]
fn resume_counts_the_failed_step_as_the_live_turn_did() {
    let gone = vec![
        "window \"Shopping\"".to_owned(),
        "  text \"Empty\"".to_owned(),
    ];
    let desk = || {
        scene().effect(
            NOTES,
            "button \"New\"",
            ScreenAction::Click,
            Effect::Replace(gone.clone()),
        )
    };
    let four = || ComputerSettings {
        max_actions: 4,
        ..Default::default()
    };
    let mut live = Logged::new(bed_with(desk(), four()));
    live.run("screen_read", input(&[]));
    let done = live.run("screen_steps", steps("click e1\ntype e2 Eggs"));
    assert_eq!(meta(&done, "failed_code"), Some(&Value::from(STALE_REF)));
    assert_eq!(meta(&done, "ran"), Some(&Value::from(2_u64)));
    let room = |b: &Bed| {
        b.run("screen_read", input(&[]));
        text(&b.run("screen_steps", steps("click e1\nclick e1\nclick e1")))
    };
    let want = "This turn has room for 2 more actions, not 3.";
    assert_eq!(room(&live.bed), want, "live");
    let again = live.resumed(scene(), four());
    assert_eq!(room(&again), want, "resumed");
}
