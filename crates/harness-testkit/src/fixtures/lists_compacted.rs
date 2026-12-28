// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! lists-compacted: thirteen short turns on the built-in `test` preset
//! with one open to-do item. A summary step after turn 6 keeps the
//! model's summary and, written by the harness, the `Open items:` block;
//! twelve reply steps after the list was last called, the stale list
//! notice comes before the next one.

use super::build::*;
use super::script::*;
use crate::tools;
use harness_core::lists::STALE_LIST;
use harness_core::*;

const ITEM: &str = "Book the train";
const SUMMARY: &str = "Goal: plan the trip. Done: dates agreed. Open: the train.";

fn notice(text: &str) -> Event {
    Event::System(System {
        origin: SystemOrigin::Notice,
        text: text.into(),
        untrusted: false,
        context: None,
        memory: Vec::new(),
        memory_policy: None,
        memory_layout: None,
    })
}

/// A summary step standing for `turns`, kept with the open items.
fn summary_step(x: &mut Script, turns: Vec<TurnId>) {
    x.s.step = Some(StepId::new(x.r.id("stp")));
    let start = StepStart {
        purpose: Purpose::Summary,
        memory_policy: None,
        model: MODEL.into(),
        params: Params {
            max_output_tokens: 256,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        tools: None,
        vision: false,
    };
    x.r.emit(&x.s, Event::StepStart(start));
    let began = x.r.now();
    x.reply(began, SUMMARY, StopReason::End, usage(900, 20));
    x.end_step(began, StepOutcome::Complete, Some(usage(900, 20)));
    let kept = format!("{SUMMARY}\n\nOpen items:\n1. [ ] {ITEM}");
    let c = Compacted {
        through_seq: x.r.events.last().map_or(0, |e| e.seq),
        trimmed: Vec::new(),
        summary: Some(Summary {
            text: kept,
            turns,
            carry: Vec::new(),
        }),
        tokens_before: 2_010,
        tokens_after: 640,
    };
    x.r.emit(&x.s, Event::Compacted(c));
}

pub fn record() -> Vec<SessionEvent> {
    let mut x = Script::on_test(Profile::Standard);
    let mut done = Vec::new();
    x.ask("Help me plan the trip; first I must book the train.");
    done.extend(x.s.turn.clone());
    let todo = tools::todo_list();
    let began = x.step(Some(vec![todo.clone()]), true);
    x.reply(began, "", StopReason::ToolUse, usage(70, 8));
    let input = Value::object([("action", Value::from("add")), ("item", Value::from(ITEM))]);
    x.r.call(&mut x.s, call("cal_0001", &todo, input, None));
    x.r.result(
        &mut x.s,
        result("cal_0001", ToolOutcome::Ok, text("Added.")),
        1,
    );
    x.end_step(began, StepOutcome::ToolCalls, Some(usage(70, 8)));
    let began = x.step(None, true);
    x.answer(began, "Noted: the train is on the list.", usage(90, 9));
    x.end_turn();
    x.r.emit_title(&mut x.s, "Help me plan the trip", TitleSource::Heuristic);
    for n in 2..=13u64 {
        x.ask(&format!("Day {n}?"));
        if n == 7 {
            summary_step(&mut x, std::mem::take(&mut done));
        }
        done.extend(x.s.turn.clone());
        if n == 12 {
            let block = format!("{STALE_LIST}\n1. [ ] {ITEM}");
            x.r.emit(&x.s, notice(&block));
        }
        let began = x.step(None, true);
        x.answer(began, "Fine.", usage(120 + n, 5));
        x.end_turn();
    }
    x.r.finish()
}
