// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! reply-cut: on the built-in `test` preset and the Intel profile,
//! written exactly as the loop writes it (header revision 7). A reply
//! saved twice while it streams, then replaced by its `assistant`; a
//! second reply saved once before the engine is killed, sealed on restart
//! from that save as `interrupted`; then a continue that extends it.

use super::build::*;
use super::script::*;
use harness_core::*;

/// A save of the running reply, `ms` after the last event.
fn save(x: &mut Script, ms: u64, said: &str) {
    x.r.advance(ms);
    let partial = AssistantPartial {
        content: text(said),
    };
    x.r.emit(&x.s, Event::AssistantPartial(partial));
}

pub fn record() -> Vec<SessionEvent> {
    let mut x = Script::on_test(Profile::Intel);
    x.ask("Count to ten.");
    let began = x.step(None, true);
    save(&mut x, 3_000, "1, 2, 3, 4, 5, 6, ");
    save(&mut x, 3_000, "7, 8, 9, 10.");
    x.answer(began, "1, 2, 3, 4, 5, 6, 7, 8, 9, 10.", usage(100, 10));
    x.end_turn();
    x.r.emit_title(&mut x.s, "Count to ten", TitleSource::Heuristic);

    // The engine is killed after the first save; what streamed after it
    // is lost.
    x.ask("Now count to forty.");
    x.step(None, true);
    save(&mut x, 3_000, "1, 2, 3, 4, 5, 6, ");
    // A minute later the session loads and seals the turn from the save.
    x.r.advance(61_500);
    let cut = Assistant {
        content: text("1, 2, 3, 4, 5, 6, "),
        stop: StopReason::Interrupted,
        stream: vec![Chunk(0, 18, 3_000)],
        usage: None,
        continues: None,
    };
    let sealed = x.r.emit(&x.s, Event::Assistant(cut));
    let attempt = Attempt {
        outcome: AttemptOutcome::Cancelled,
        error: None,
        content: Vec::new(),
        usage: None,
        retry: 0,
        will_retry: false,
    };
    x.r.emit(&x.s, Event::Attempt(attempt));
    let end = StepEnd {
        outcome: StepOutcome::Cancelled,
        duration_ms: 0,
        usage: None,
    };
    x.r.emit(&x.s, Event::StepEnd(end));
    x.s.step = None;
    let end = TurnEnd {
        stop: TurnStop::Interrupted,
        steps: 0,
        duration_ms: 0,
        usage: Usage::default(),
        reason: Some("The session restarted during this turn.".into()),
        error: None,
        budget: None,
    };
    x.r.emit(&x.s, Event::TurnEnd(end));

    // The person asks to go on.
    x.r.advance(30_000);
    x.r.turn(&mut x.s, Cause::Continue, None);
    x.turn_at = x.r.now();
    x.turn_usage = Usage::default();
    x.steps = 0;
    let began = x.step(None, true);
    x.r.advance(200);
    let rest = Assistant {
        content: text("7, 8, 9, 10."),
        stop: StopReason::End,
        stream: vec![Chunk(0, 12, 100)],
        usage: Some(usage(100, 10)),
        continues: Some(sealed),
    };
    x.r.emit(&x.s, Event::Assistant(rest));
    x.turn_usage = usage(100, 10);
    x.end_step(began, StepOutcome::Complete, Some(usage(100, 10)));
    x.end_turn();
    x.r.finish()
}
