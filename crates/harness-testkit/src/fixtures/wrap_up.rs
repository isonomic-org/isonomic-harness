// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! wrap-up: on an app's own preset, the built-in `test` preset with a step
//! limit of 3 and `limits.wrap_up` on, and the Intel profile, written
//! exactly as the loop writes it. A turn spends its three steps on calls;
//! the notice then asks for a closing answer, and the call that answer
//! holds is refused without running. The turn ends with its step budget.
//! A second turn still reads the notice in its history.

use super::build::*;
use super::script::*;
use crate::tools;
use harness_core::*;

pub fn record() -> Vec<SessionEvent> {
    let mut x = Script::on("three-steps", Profile::Intel);
    x.ask("Tell me the time, three times, a little apart.");
    let mut offered = Some(vec![tools::now()]);
    for (i, minute) in ["04:00", "04:01", "04:02"].iter().enumerate() {
        let began = x.step(offered.take(), true);
        let said = format!("Saturday, 14 November 2026, {minute} (America/New_York, UTC-05:00)");
        let used = usage(40 + 20 * i as u64, 6);
        x.now_call(began, &format!("cal_{:04}", i + 1), &said, used);
    }

    // The limit is reached with results nobody has answered from.
    x.r.emit(
        &x.s,
        Event::System(System {
            untrusted: false,
            memory_layout: None,
            origin: SystemOrigin::Notice,
            memory: Vec::new(),
            memory_policy: None,
            text: runtime::WRAP_UP_NOTICE.into(),
            context: None,
        }),
    );
    let began = x.step(None, false);
    let used = usage(110, 24);
    x.reply(
        began,
        "It was 04:00, then 04:01, then 04:02 in New York.",
        StopReason::ToolUse,
        used,
    );
    let input = Value::object(Vec::<(String, Value)>::new());
    x.r.call(&mut x.s, call("cal_0004", &tools::now(), input, None));
    let mut refused = result("cal_0004", ToolOutcome::Error, text(runtime::NO_CALL_NOW));
    refused.error = Some(ErrorInfo::new(
        runtime::errors::TOOL_NOT_NOW,
        runtime::NO_CALL_NOW,
    ));
    x.r.emit(&x.s, Event::ToolResult(refused));
    x.end_step(began, StepOutcome::Complete, Some(used));
    let hit = BudgetHit {
        kind: BudgetKind::Steps,
        limit: 3,
        used: 3,
    };
    x.end_turn_as(
        TurnStop::Budget,
        Some("the turn reached its steps budget."),
        Some(hit),
    );

    x.ask("Thanks. Which was the last?");
    let began = x.step(None, true);
    x.answer(began, "04:02.", usage(130, 4));
    x.end_turn();
    x.r.emit_title(
        &mut x.s,
        "Tell me the time, three times, a little",
        TitleSource::Heuristic,
    );
    x.r.finish()
}
