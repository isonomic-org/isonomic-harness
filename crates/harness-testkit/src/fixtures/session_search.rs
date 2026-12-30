// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! session-search-this: eight turns. The person names a kestrel in turn
//! 2; a summary compaction at the start of turn 7 replaces turns 1 to 6,
//! so the model no longer reads that word. In turn 8 the model calls
//! `session_search {query: "kestrel", session: "this"}` and gets the one
//! passage back from the log. The preset links no context, so the
//! turns carry no context record.

use super::build::*;
use crate::recorder::{Ctx, Recorder};
use harness_core::kits::memory::{memory_spec, SESSION_SEARCH};
use harness_core::text::utc_minute;
use harness_core::*;

/// What the person said in turn 2.
pub const SAID: &str = "On my walk I saw a kestrel hovering over the old mill.";

const TURNS: [(&str, &str); 6] = [
    (
        "I am planning a weekend walk.",
        "Lovely. Where will you go?",
    ),
    (SAID, "What a sight. They hover while they hunt."),
    ("The path was muddy.", "Good boots help on muddy paths."),
    (
        "Any tips for a picnic?",
        "Bring water, fruit and a light blanket.",
    ),
    (
        "What about the weather?",
        "Check the forecast the night before.",
    ),
    ("Thanks, that helps.", "Enjoy your walk."),
];

fn answer(r: &mut Recorder, s: &mut Ctx, tools: Option<Vec<ToolSpec>>, said: &str) {
    r.step(s, Purpose::Reply, tools);
    r.reply(s, text(said), StopReason::End, None);
    r.end_step(s, StepOutcome::Complete);
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, "You are a helpful assistant.");
    let search = memory_spec(SESSION_SEARCH).expect("session_search");
    // Listed on the first step only, as the loop writes an unchanged list.
    let mut listed = false;
    let mut tools = || (!std::mem::replace(&mut listed, true)).then(|| vec![search.clone()]);
    let mut turns = Vec::new();
    let mut said_at = 0;
    for (says, reply) in TURNS {
        r.advance(30_000);
        r.turn(&mut s, Cause::User, None);
        r.user(&mut s, says);
        if says == SAID {
            said_at = r.events.last().map_or(0, |e| e.at);
        }
        answer(&mut r, &mut s, tools(), reply);
        r.end_turn(&mut s, TurnStop::Done, None);
        turns.push(s.turn.clone().expect("a turn"));
    }

    // Turn 7: a summary replaces turns 1 to 6.
    r.advance(30_000);
    r.turn(&mut s, Cause::User, None);
    r.user(&mut s, "Let us plan the next one.");
    let through = r.events.last().map_or(0, |e| e.seq);
    r.step(&mut s, Purpose::Summary, None);
    let summary = "Goal: plan weekend walks. Done: tips on boots, picnics and weather. State: none. Decisions: none. Open: the next walk.";
    r.reply(&mut s, text(summary), StopReason::End, None);
    r.end_step(&mut s, StepOutcome::Complete);
    let compacted = Compacted {
        through_seq: through,
        trimmed: Vec::new(),
        summary: Some(Summary {
            text: summary.into(),
            turns,
            carry: Vec::new(),
        }),
        tokens_before: 2_100,
        tokens_after: 600,
    };
    r.emit(&s, Event::Compacted(compacted));
    answer(&mut r, &mut s, tools(), "Happy to. Which area?");
    r.end_turn(&mut s, TurnStop::Done, None);

    // Turn 8: the model reads back what the summary left out.
    r.advance(30_000);
    r.turn(&mut s, Cause::User, None);
    r.user(&mut s, "Which bird did I see last time?");
    r.step(&mut s, Purpose::Reply, tools());
    r.reply(&mut s, vec![], StopReason::ToolUse, None);
    let input = Value::object([
        ("query", Value::from("kestrel")),
        ("session", Value::from("this")),
    ]);
    r.call(&mut s, call("cal_0001", &search, input, None));
    let found = format!(
        "this conversation | 1 match\n[{}] you: {SAID}",
        utc_minute(said_at)
    );
    let mut done = result("cal_0001", ToolOutcome::Ok, text(&found));
    done.meta = Some(Value::object([(
        "sessions",
        Value::object([
            ("shape", Value::from("within")),
            ("hits", Value::from(1u64)),
        ]),
    )]));
    r.result(&mut s, done, 20);
    r.end_step(&mut s, StepOutcome::ToolCalls);
    answer(&mut r, &mut s, tools(), "A kestrel, over the old mill.");
    r.end_turn(&mut s, TurnStop::Done, None);
    r.finish()
}
