// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A reply saves only what the live channel showed: a call written as
//! text, or a reply that may yet be one call object, is never saved, so a
//! reply sealed from its saves after a crash never shows call syntax.
//! Each new attempt of a step saves its own reply from its start.

mod common;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;

/// The engine is killed; a new session resumes from the log alone.
fn reload(d: Driver, tools: Vec<ToolSpec>) -> Driver {
    let events = d.s.events().to_vec();
    let mut cfg = Config::new(preset("test"), None, tools);
    cfg.profile = Some(Profile::Standard);
    let now = d.now + 60_000;
    let (s, outs) = Session::resume(cfg, SessionId::from("ses_0001"), events, now);
    Driver {
        s,
        now,
        requests: d.requests,
        runs: Vec::new(),
        outs,
    }
}

fn partials(d: &Driver) -> Vec<Vec<Block>> {
    let own = d.own().into_iter().filter_map(|e| match &e.event {
        Event::AssistantPartial(p) => Some(p.content.clone()),
        _ => None,
    });
    own.collect()
}

fn sealed(d: &Driver) -> Vec<Vec<Block>> {
    let own = d.own().into_iter().filter_map(|e| match &e.event {
        Event::Assistant(a) if a.stop == StopReason::Interrupted => Some(a.content.clone()),
        _ => None,
    });
    own.collect()
}

/// Stream `parts`, one every `gap` ms; what the live channel showed.
fn stream(d: &mut Driver, parts: &[&str], gap: u64) -> String {
    let mut live = String::new();
    for p in parts {
        d.advance(gap);
        for o in d.model(ModelEvent::Text((*p).into())) {
            if let Output::Delta(x) = o {
                live.push_str(&x.text);
            }
        }
    }
    live
}

fn react() -> Vec<ToolSpec> {
    vec![spec("react", ToolKind::Client, &[], Concurrency::Serial)]
}

#[test]
fn a_call_written_as_text_is_never_saved_nor_sealed_as_reply_text() {
    let mut d = Driver::with_profile(
        Config::new(preset("test"), None, react()),
        Profile::Standard,
    );
    d.user("Hi");
    let parts = [
        "Let me check. ",
        "<tool_call><function=react>",
        "<parameter=emoji>x</parameter></function></tool_call>",
        " ok then more text",
    ];
    let live = stream(&mut d, &parts, 1_600);
    let mut saved = Vec::new();
    for p in partials(&d) {
        extend_reply(&mut saved, &p);
    }
    assert_eq!(
        saved,
        [Block::text(live.clone())],
        "what is saved is what showed"
    );
    let d = reload(d, react());
    assert_eq!(sealed(&d), [vec![Block::text(live)]]);
    let history = texts(&d.history());
    assert!(
        !history.iter().any(|t| t.contains("tool_call")),
        "{history:?}"
    );
    d.check();
}

#[test]
fn a_reply_that_may_be_one_call_object_saves_only_its_reasoning() {
    let mut d = Driver::with_profile(
        Config::new(preset("test"), None, react()),
        Profile::Standard,
    );
    d.user("Hi");
    d.advance(500);
    d.model(ModelEvent::Text(
        "{\"name\": \"react\", \"arguments\": {\"emoji\"".into(),
    ));
    d.advance(3_500);
    d.model(ModelEvent::Reasoning("hmm".into()));
    let reasoning = Block::Reasoning {
        text: "hmm".into(),
        elapsed_ms: None,
    };
    assert_eq!(partials(&d), [vec![reasoning.clone()]]);
    let d = reload(d, react());
    assert_eq!(sealed(&d), [vec![reasoning]], "never sealed as text");
    d.check();
}

#[test]
fn a_retry_saves_its_own_reply_from_its_first_byte() {
    let mut d = Driver::new(vec![]);
    d.user("Count.");
    stream(&mut d, &["1, 2, ", "3, 4, ", "5, 6, "], 1_400);
    assert_eq!(partials(&d), [vec![Block::text("1, 2, 3, 4,")]]);
    d.model_error(ErrorInfo::transient("model.overloaded", "Busy, try again."));
    d.wait_out();
    let parts = [
        "one two three four five six seven ",
        "eight nine ten ",
        "eleven",
    ];
    stream(&mut d, &parts, 1_600);
    let d = reload(d, vec![]);
    let all = "one two three four five six seven eight nine ten eleven";
    assert_eq!(sealed(&d), [vec![Block::text(all)]]);
    d.check();
}

#[test]
fn a_retry_after_a_longer_reply_saves_multibyte_text_whole() {
    let mut d = Driver::new(vec![]);
    d.user("Write.");
    // The first attempt saves 29 bytes; byte 29 of the retry's text is
    // inside a character.
    stream(&mut d, &["aaaaaaaaa ", "bbbbbbbbb cccccc ok"], 1_400);
    assert_eq!(
        partials(&d),
        [vec![Block::text("aaaaaaaaa bbbbbbbbb cccccc ok")]]
    );
    d.model_error(ErrorInfo::transient("model.overloaded", "Busy, try again."));
    d.wait_out();
    stream(&mut d, &["ééééééééééééé", "ééé "], 1_600);
    stream(&mut d, &["fin"], 3_000);
    let saved: Vec<_> = partials(&d).into_iter().skip(1).collect();
    let whole = "é".repeat(16);
    assert_eq!(
        saved,
        [vec![Block::text(&whole)], vec![Block::text(" fin")]]
    );
    let d = reload(d, vec![]);
    assert_eq!(sealed(&d), [vec![Block::text(format!("{whole} fin"))]]);
    d.check();
}

#[test]
fn an_empty_reply_asked_again_saves_the_new_reply_from_its_start() {
    let mut d = Driver::new(vec![]);
    d.user("Think.");
    d.advance(3_200);
    d.model(ModelEvent::Reasoning("Thinking it over for a while".into()));
    assert_eq!(partials(&d).len(), 1);
    // Only reasoning: the reply is empty and the same request goes again.
    d.done(ModelStop::End);
    stream(&mut d, &["Here", " it is."], 1_600);
    let d = reload(d, vec![]);
    assert_eq!(sealed(&d), [vec![Block::text("Here it is.")]]);
    d.check();
}
