// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! summary-prefix: on the built-in `test` preset (budget 2,000 tokens, one
//! turn kept whole) and the standard profile, written exactly as the loop
//! writes it. Two turns read the office clocks, whose long results are
//! trimmed when the third turn passes the budget; the fourth passes it
//! again, so a summary step runs on the conversation's own prefix and its
//! summary carries the person's two messages word for word. Two later
//! summary replies are not kept (one cut at its token limit, one empty),
//! so the guard turns summary steps off. The model server counts more
//! tokens than the table, so its reported usage anchors the estimate.

use super::build::*;
use crate::recorder::{stream_for, Ctx, Recorder};
use crate::tools;
use harness_core::*;

/// The prompt of the built-in `test` preset.
const PROMPT: &str = "You are a test assistant.";
const MODEL: &str = "test:scripted";

fn usage(input: u64, output: u64) -> Usage {
    Usage {
        input_tokens: input,
        output_tokens: output,
        ..Usage::default()
    }
}

/// The office clocks at `hour` in New York: a result long enough to be
/// trimmed.
fn clocks(hour: u32) -> String {
    const OFFICES: &[(&str, i32)] = &[
        ("New York", 0),
        ("Toronto", 0),
        ("Chicago", -1),
        ("Denver", -2),
        ("Los Angeles", -3),
        ("Vancouver", -3),
        ("Honolulu", -5),
        ("Mexico City", -1),
        ("Bogota", 0),
        ("Lima", 0),
        ("Santiago", 2),
        ("Buenos Aires", 2),
        ("Sao Paulo", 2),
        ("Reykjavik", 5),
        ("Dublin", 5),
        ("London", 5),
        ("Lisbon", 5),
        ("Madrid", 6),
        ("Paris", 6),
        ("Amsterdam", 6),
        ("Berlin", 6),
        ("Zurich", 6),
        ("Rome", 6),
        ("Stockholm", 6),
        ("Warsaw", 6),
        ("Athens", 7),
        ("Helsinki", 7),
        ("Istanbul", 8),
        ("Nairobi", 8),
        ("Dubai", 9),
        ("Karachi", 10),
        ("Mumbai", 10),
        ("Dhaka", 11),
        ("Bangkok", 12),
        ("Singapore", 13),
        ("Hong Kong", 13),
        ("Taipei", 13),
        ("Seoul", 14),
        ("Tokyo", 14),
        ("Sydney", 16),
        ("Auckland", 18),
    ];
    let mut out =
        format!("Saturday, 14 November 2026, {hour:02}:00 (America/New_York, UTC-05:00). Offices:");
    for (city, shift) in OFFICES {
        let h = (hour as i32 + shift).rem_euclid(24);
        out.push_str(&format!("\n{city} {h:02}:00, open 09:00-17:00"));
    }
    out
}

struct Script {
    r: Recorder,
    s: Ctx,
    turn_at: Millis,
    turn_usage: Usage,
    steps: u32,
}

impl Script {
    /// The person's message opens a turn.
    fn ask(&mut self, said: &str) {
        self.r.advance(30_000);
        self.r.turn(&mut self.s, Cause::User, None);
        self.turn_at = self.r.now();
        self.turn_usage = Usage::default();
        self.steps = 0;
        self.r.user(&mut self.s, said);
        self.r.context(&mut self.s, None);
    }

    /// `step.start`; returns when it began.
    fn step(&mut self, purpose: Purpose, tools: Option<Vec<ToolSpec>>) -> Millis {
        self.s.step = Some(StepId::new(self.r.id("stp")));
        let (max_output_tokens, model) = match purpose {
            Purpose::Summary => (512, MODEL),
            Purpose::Title => (runtime::TITLE_TOKENS, MODEL),
            _ => (256, MODEL),
        };
        if purpose == Purpose::Reply {
            self.steps += 1;
        }
        let start = StepStart {
            purpose,
            memory_policy: None,
            model: model.into(),
            params: Params {
                max_output_tokens,
                reasoning: Reasoning::Off,
                options: Default::default(),
            },
            tools,
            vision: false,
        };
        self.r.emit(&self.s, Event::StepStart(start));
        self.r.now()
    }

    /// The reply of a step that began at `began`.
    fn reply(&mut self, began: Millis, say: &str, stop: StopReason, used: Usage) {
        let content = if say.is_empty() { vec![] } else { text(say) };
        let (stream, took) = stream_for(&content, self.s.rate, 450);
        self.r
            .advance((began + u64::from(took)).saturating_sub(self.r.now()));
        let assistant = Assistant {
            content,
            stop,
            stream,
            usage: Some(used),
            continues: None,
        };
        self.r.emit(&self.s, Event::Assistant(assistant));
        self.turn_usage = self.turn_usage.plus(used);
    }

    fn end_step(&mut self, began: Millis, outcome: StepOutcome, used: Usage) {
        self.r.advance(20);
        let end = StepEnd {
            outcome,
            duration_ms: self.r.now() - began,
            usage: Some(used),
        };
        self.r.emit(&self.s, Event::StepEnd(end));
        self.s.step = None;
    }

    /// A whole reply step.
    fn answer(&mut self, tools: Option<Vec<ToolSpec>>, say: &str, used: Usage) {
        let began = self.step(Purpose::Reply, tools);
        self.reply(began, say, StopReason::End, used);
        self.end_step(began, StepOutcome::Complete, used);
    }

    /// A reply step that calls `now`, and its long result.
    fn clock_step(&mut self, tools: Option<Vec<ToolSpec>>, call_id: &str, hour: u32, used: Usage) {
        let began = self.step(Purpose::Reply, tools);
        self.reply(began, "", StopReason::ToolUse, used);
        let input = Value::object(Vec::<(String, Value)>::new());
        self.r
            .call(&mut self.s, call(call_id, &tools::now(), input, None));
        let done = result(call_id, ToolOutcome::Ok, text(&clocks(hour)));
        self.r.result(&mut self.s, done, 2);
        self.end_step(began, StepOutcome::ToolCalls, used);
    }

    fn end_turn(&mut self) {
        self.r.advance(10);
        let end = TurnEnd {
            stop: TurnStop::Done,
            steps: self.steps,
            duration_ms: self.r.now() - self.turn_at,
            usage: self.turn_usage,
            reason: None,
            error: None,
            budget: None,
        };
        self.r.emit(&self.s, Event::TurnEnd(end));
    }

    fn compacted(&mut self, c: Compacted) {
        self.r.emit(&self.s, Event::Compacted(c));
    }

    fn turn(&self) -> TurnId {
        self.s.turn.clone().expect("a turn")
    }

    fn through(&self) -> Seq {
        self.r.events.last().map_or(0, |e| e.seq)
    }
}

fn trim(call: &str, hour: u32) -> Trim {
    Trim {
        call: CallId::from(call),
        original_bytes: clocks(hour).len() as u64,
        head_bytes: 256,
        tail_bytes: 128,
    }
}

pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "test", Profile::Standard);
    s.model = MODEL.into();
    r.preset_prompt(&mut s, PROMPT);
    let mut x = Script {
        r,
        s,
        turn_at: 0,
        turn_usage: Usage::default(),
        steps: 0,
    };

    // Turn 1: the office clocks; a model title.
    x.ask("What time is it in each of our offices?");
    let t1 = x.turn();
    x.clock_step(Some(vec![tools::now()]), "cal_0001", 4, usage(420, 6));
    x.answer(
        None,
        "It is 04:00 in New York; the list has every office.",
        usage(1_210, 18),
    );
    x.end_turn();
    let began = x.step(Purpose::Title, None);
    x.reply(began, "Office clocks", StopReason::End, usage(1_290, 3));
    x.end_step(began, StepOutcome::Complete, usage(1_290, 3));
    x.r.emit_title(&mut x.s, "Office clocks", TitleSource::Model);

    // Turn 2: the clocks again, an hour on.
    x.ask("And an hour from now?");
    let t2 = x.turn();
    x.clock_step(None, "cal_0002", 5, usage(1_260, 6));
    x.answer(
        None,
        "At 05:00 in New York, Tokyo is at 19:00.",
        usage(1_980, 16),
    );
    x.end_turn();

    // Turn 3: over the budget; both clock lists are trimmed.
    x.ask("Which offices are open then?");
    let t3 = x.turn();
    let through = x.through();
    x.compacted(Compacted {
        through_seq: through,
        trimmed: vec![trim("cal_0001", 4), trim("cal_0002", 5)],
        summary: None,
        tokens_before: 2_032,
        tokens_after: 1_410,
    });
    x.answer(
        None,
        "Sydney, Tokyo, Seoul and Taipei are open.",
        usage(1_990, 14),
    );
    x.end_turn();

    // Turn 4: over the budget again with nothing left to trim: a summary
    // step on the conversation's prefix, carrying both of the person's
    // first messages.
    x.ask("Thanks. Book a call with Tokyo at 19:00 New York time.");
    let began = x.step(Purpose::Summary, None);
    let summary = "Goal: office times. Done: two clock lists read (04:00, 05:00 New York). State: none. Decisions: none. Open: nothing.";
    x.reply(began, summary, StopReason::End, usage(2_020, 40));
    x.end_step(began, StepOutcome::Complete, usage(2_020, 40));
    let through = x.through();
    x.compacted(Compacted {
        through_seq: through,
        trimmed: vec![],
        summary: Some(Summary {
            text: summary.into(),
            turns: vec![t1.clone(), t2.clone()],
            carry: vec![t1, t2],
        }),
        tokens_before: 2_047,
        tokens_after: 1_749,
    });
    x.answer(
        None,
        "I cannot book calls; 19:00 in New York is 09:00 in Tokyo.",
        usage(1_990, 18),
    );
    x.end_turn();
    let _ = t3;

    // Turn 5: over the budget; the summary reply reaches its token limit,
    // so it is not kept, and the reply runs over the soft budget.
    x.ask("Then draft the invitation for me to send.");
    let began = x.step(Purpose::Summary, None);
    let cut = "Goal: office times and a call with Tokyo. ".repeat(15);
    x.reply(began, &cut, StopReason::MaxTokens, usage(2_030, 512));
    x.end_step(began, StepOutcome::Complete, usage(2_030, 512));
    x.answer(
        None,
        "Subject: Call at 19:00 New York, 09:00 Tokyo.",
        usage(2_040, 16),
    );
    x.end_turn();

    // Turn 6: the second summary reply is empty, so it is not kept
    // either; two strikes, and summary steps are off from here on.
    x.ask("Add the agenda.");
    let began = x.step(Purpose::Summary, None);
    x.reply(began, "", StopReason::End, usage(2_070, 0));
    x.end_step(began, StepOutcome::Complete, usage(2_070, 0));
    x.answer(None, "Agenda: times, then the booking.", usage(2_080, 12));
    x.end_turn();
    x.r.finish()
}
