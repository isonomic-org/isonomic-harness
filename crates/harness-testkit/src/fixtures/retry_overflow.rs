// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! retry-overflow: on the built-in `test` preset (budget 2,000 tokens) and
//! the Intel profile (no summaries, the heuristic title), written exactly
//! as the loop writes it. The first reply fails with a rate limit whose
//! server asks for a 3,000 ms wait, and the retry answers after it. Twice
//! the model server then finds a request longer than its context: the
//! attempt and a failed step, the window shrunk to 85 and then 70
//! percent, the older clock list trimmed, and a new reply step that
//! answers.

use super::script::*;
use crate::tools;
use harness_core::*;

pub fn record() -> Vec<SessionEvent> {
    let mut x = Script::on_test(Profile::Intel);

    // Turn 1: a rate limit with the server's own wait, then the retry.
    x.ask("What time is it in each of our offices?");
    let began = x.step(Some(vec![tools::now()]), true);
    let limited = ErrorInfo::transient(
        runtime::errors::MODEL_RATE_LIMITED,
        "The model server is busy. Retry after 3000 ms.",
    )
    .retry_after(3_000);
    x.attempt(limited, true);
    x.r.advance(3_000);
    x.clock_call(began, "cal_0001", 4, usage(40, 6));
    let began = x.step(None, true);
    let say = "It is 04:00 in New York; the list has every office.";
    x.answer(began, say, usage(60, 18));
    x.end_turn();
    x.r.emit_title(
        &mut x.s,
        "What time is it in each of our",
        TitleSource::Heuristic,
    );

    // Turn 2: the clocks again; the next request overflows, so the window
    // is 85 percent of what it was and the first list is trimmed.
    x.ask("And an hour from now?");
    let began = x.step(None, true);
    x.clock_call(began, "cal_0002", 5, usage(70, 6));
    let began = x.step(None, true);
    x.overflow(began, trim("cal_0001", 4), 1_451, 960);
    let began = x.step(None, false);
    x.answer(
        began,
        "At 05:00 in New York, Tokyo is at 19:00.",
        usage(80, 16),
    );
    x.end_turn();

    // Turn 3: a second overflow; the window is 70 percent of what it was
    // and the second list is trimmed.
    x.ask("Which offices are open then?");
    let began = x.step(None, true);
    x.clock_call(began, "cal_0003", 6, usage(90, 6));
    let began = x.step(None, true);
    x.overflow(began, trim("cal_0002", 5), 1_649, 1_158);
    let began = x.step(None, false);
    x.answer(began, "Sydney and Tokyo are open.", usage(100, 8));
    x.end_turn();
    x.r.finish()
}
