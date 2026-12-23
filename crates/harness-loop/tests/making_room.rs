// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Making room when the usual path fails: a model with a measured token
//! rate, a summary that comes back empty after an overflow, an overflow
//! nothing can be done about, a compaction asked for before a continue,
//! and a server that reports an absurd count.

mod common;
use common::*;
use harness_core::*;
use harness_log::tokens::Rate;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;

/// Text of about `tokens` tokens that never repeats itself.
fn words(tokens: usize) -> String {
    (0..tokens * 2 / 3).map(|i| format!("w{i} ")).collect()
}

fn overflow() -> ErrorInfo {
    ErrorInfo::new(runtime::errors::CONTEXT_OVERFLOW, "Too long.")
}

fn compactions(d: &Driver) -> usize {
    d.types().iter().filter(|t| *t == "compacted").count()
}

fn purpose(d: &Driver) -> Purpose {
    let start = d.last_of(|e| match e {
        Event::StepStart(s) => Some(s.purpose.clone()),
        _ => None,
    });
    start.expect("a step")
}

fn turn_end(d: &Driver) -> TurnEnd {
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    end.expect("the turn ended")
}

/// A turn with a reply of about `first` tokens, a short one, then a third
/// message: its first step has started.
fn chat(cfg: Config, profile: Profile, first: usize) -> Driver {
    let mut d = Driver::with_profile(cfg, profile);
    for (text, reply) in [("Write.", words(first).as_str()), ("Thanks.", "Sure.")] {
        d.user(text);
        d.reply(reply);
        if d.s.running() {
            d.reply("Notes");
        }
    }
    d.user("And now?");
    d
}

fn cfg() -> Config {
    Config::new(preset("test"), None, vec![]).with_context(16_000)
}

/// Every plan and every estimate of a kept summary counts with the
/// model's own rate, so a summary longer than what it replaces is dropped.
#[test]
fn a_measured_rate_holds_for_plans_and_summaries() {
    let rate = Some(500);
    let mut d = chat(cfg().with_rate(rate), Profile::Standard, 1_500);
    assert_eq!(purpose(&d), Purpose::Summary);
    d.reply(&words(1_700));
    let kept = d.last_of(|e| match e {
        Event::Compacted(c) if c.summary.is_some() => Some(c.tokens_after),
        _ => None,
    });
    assert_eq!(kept, None, "it saves nothing");
    d.reply("Now this.");
    // A short one is kept, with the number the next request has.
    let mut d = chat(cfg().with_rate(rate), Profile::Standard, 1_500);
    d.reply("The person got a long note.");
    let after = d.last_of(|e| match e {
        Event::Compacted(c) => Some(c.tokens_after),
        _ => None,
    });
    let sent = d.last_request().estimate_with(Rate { per_kchar: rate });
    assert_eq!(after, Some(sent));
    d.check();
}

/// The summary that was to make room is empty: what the server refused is
/// not sent again.
#[test]
fn an_empty_summary_after_an_overflow_sends_nothing_twice() {
    let mut d = chat(cfg(), Profile::Standard, 1_500);
    assert_eq!(purpose(&d), Purpose::Reply);
    let refused = d.last_request().bytes();
    d.model_error(overflow());
    assert_eq!(purpose(&d), Purpose::Summary);
    let asked = d.requests.len();
    d.done(ModelStop::End);
    let again = d.requests[asked..].iter().any(|r| r.1.bytes() == refused);
    assert!(!again, "the refused request went out again");
    assert_eq!(turn_end(&d).stop, TurnStop::Failed);
    d.check();
}

/// With a summary that is kept, the reply step asks again as before.
#[test]
fn a_kept_summary_after_an_overflow_asks_again() {
    let mut d = chat(cfg(), Profile::Standard, 1_500);
    d.model_error(overflow());
    d.reply("The person got a long note.");
    assert_eq!((purpose(&d), compactions(&d)), (Purpose::Reply, 1));
    d.reply("Now this.");
    assert_eq!(turn_end(&d).stop, TurnStop::Done);
    d.check();
}

/// Nothing can be made smaller although the estimate fits: the message
/// does not blame the length of what the person just wrote.
#[test]
fn an_overflow_with_no_room_to_make_says_so() {
    let mut d = chat(cfg(), Profile::Intel, 1_000);
    d.model_error(overflow());
    let end = turn_end(&d);
    let err = end.error.expect("an error");
    assert_eq!(err.code, runtime::errors::CONTEXT_TOO_LARGE);
    let said = "The conversation is too long for the model";
    assert!(err.message.starts_with(said), "{}", err.message);
}

/// A continue cannot summarise, so the request waits for the next turn.
#[test]
fn an_asked_compaction_outlasts_a_continue() {
    let mut d = chat(cfg(), Profile::Standard, 1_500);
    d.model(ModelEvent::Text("Part of".into()));
    d.send(Input::Cancel);
    d.send(Input::Compact);
    d.send(Input::Continue);
    assert_eq!(purpose(&d), Purpose::Reply);
    d.reply(" the answer.");
    d.user("Next.");
    assert_eq!(purpose(&d), Purpose::Summary);
}

#[test]
fn an_absurd_reported_count_is_not_believed() {
    let mut d = Driver::with(cfg());
    d.user("Hi");
    d.model(ModelEvent::Text("Hello.".into()));
    let usage = Usage {
        input_tokens: u64::MAX,
        output_tokens: 5,
        ..Usage::default()
    };
    let stop = ModelStop::End;
    d.model(ModelEvent::Done { stop, usage });
    if d.s.running() {
        d.reply("Greeting");
    }
    d.user("Again");
    d.reply("Yes?");
    assert_eq!(turn_end(&d).stop, TurnStop::Done);
    d.check();
}
