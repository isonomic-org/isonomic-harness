// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! compact-request: on the built-in `test` preset (budget 2,000 tokens)
//! and the Intel profile (no summaries), written exactly as the loop
//! writes it. Twelve short turns, two of them with a long clock list,
//! stay under the budget; the person then asks for a compaction, so the
//! next turn starts by trimming the oldest list down to the low-water
//! mark before its first step. The request itself is not in the log,
//! which ends while the call of that step is open.

use super::script::*;
use crate::tools;
use harness_core::*;

pub fn record() -> Vec<SessionEvent> {
    let mut x = Script::on_test(Profile::Intel);
    let mut offered = Some(vec![tools::now()]);
    for i in 1..=12u32 {
        x.ask(&format!("Question {i}."));
        let size = 30 + 10 * u64::from(i);
        if i <= 2 {
            let began = x.step(offered.take(), true);
            x.clock_call(began, &format!("cal_{i:04}"), 3 + i, usage(size, 6));
        }
        let began = x.step(None, true);
        x.answer(began, &format!("Answer {i}."), usage(size, 4));
        x.end_turn();
        if i == 1 {
            x.r.emit_title(&mut x.s, "Question 1", TitleSource::Heuristic);
        }
    }

    // Asked for between the turns.
    x.ask("Now that there is room, what is the time in Tokyo?");
    x.compacted(vec![trim("cal_0001", 4)], 1_855, 1_364);
    let began = x.step(None, true);
    x.open_call(began, "cal_0003", usage(160, 6));
    x.r.finish()
}
