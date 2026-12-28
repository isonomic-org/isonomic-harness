// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ask calls in the chat preset: kept by preset, profile and model,
//! validated in full before the app sees them, one retry per tool per
//! turn and then "Ask in words instead.", and otherwise plain client
//! calls: open until the app answers, awaiting client when it goes.

mod common;
use common::*;
use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::*;
use harness_loop::*;
use harness_tools::{QuestionSpec, ToolDone, ToolOutput};

const FORM: &str = r#"{"title": "Book the table", "fields": [{"name": "name", "label": "Name", "kind": "text"}, {"name": "seating", "label": "Seating", "kind": "select", "options": ["Inside", "Terrace"]}]}"#;
const NO_OPTIONS: &str = r#"{"title": "Book the table", "fields": [{"name": "seating", "label": "Seating", "kind": "select"}]}"#;
const NO_TITLE: &str = r#"{"fields": [{"name": "name", "label": "Name", "kind": "text"}]}"#;
const DECISIONS: &str = r#"{"decisions": [{"id": "send", "title": "Send it today?", "primary": "Send", "secondary": "Wait"}]}"#;
const NO_DECISIONS: &str = r#"{"decisions": []}"#;
const ANSWER: &str = r#"{"answered":true,"values":{"name":"Ana","seating":"Terrace"}}"#;
const SKIPPED: &str = r#"{"answered":false,"reason":"skipped"}"#;

const LISTED: [&str; 4] = ["ask_form", "ask_decisions", "ask_time_slot", "ask_period"];

/// What an app registers: every ask spec, and a tool of its own. The
/// preset's engine tools come first.
fn registered() -> Vec<ToolSpec> {
    let mut tools = vec![spec("ask_user", ToolKind::Engine, &[], Concurrency::Serial)];
    tools.push(spec(
        "insert_note",
        ToolKind::Client,
        &[],
        Concurrency::Serial,
    ));
    tools.extend(ASK_SPECS.iter().map(ask_tool_spec));
    tools
}

fn chat(profile: Profile) -> Driver {
    Driver::with_profile(Config::new(preset("chat"), None, registered()), profile)
}

fn ask_names(tools: &[ToolSpec]) -> Vec<String> {
    let known = |t: &&ToolSpec| ask::ask_spec(&t.name).is_some();
    tools.iter().filter(known).map(|t| t.name.clone()).collect()
}

fn names(tools: &[ToolSpec]) -> Vec<String> {
    tools.iter().map(|t| t.name.clone()).collect()
}

fn results(d: &Driver) -> Vec<ToolResult> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

fn text_of(r: &ToolResult) -> String {
    r.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn statuses(d: &Driver) -> Vec<SessionStatus> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::SessionStatus(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_valid_ask_goes_to_the_app_and_stays_open_until_it_answers() {
    let mut d = chat(Profile::Standard);
    d.user("Book a table for Friday.");
    d.call_tools(&[("ask_form", FORM)]);
    let call = d
        .last_of(|e| match e {
            Event::ToolCall(c) => Some(c.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(call.kind, ToolKind::Client);
    assert!(call.effects.is_empty());
    assert_eq!(d.runs.len(), 1, "the call reached the app");
    assert_eq!(d.runs[0].0.call, call.call);
    assert!(results(&d).is_empty(), "the call is open");
    assert!(!d.types().iter().any(|t| t == "approval.request"));
    // A connected app has no deadline: nothing happens however long it takes.
    d.advance(3_600_000);
    d.send(Input::Tick);
    assert!(results(&d).is_empty());
    assert!(statuses(&d).is_empty());
    // The answer is the call's result, as the app sent it.
    d.tool_ok(&call.call, ANSWER);
    let r = &results(&d)[0];
    assert_eq!(r.outcome, ToolOutcome::Ok);
    assert_eq!(text_of(r), ANSWER);
    assert_eq!(r.display, None);
    assert!(texts(&d.history()).iter().any(|t| t == ANSWER));
    d.reply("Booked under Ana, on the terrace.");
    assert!(d.types().iter().any(|t| t == "turn.end"));
    d.check();
}

#[test]
fn a_bad_ask_is_retried_once_then_asked_in_words() {
    let mut d = chat(Profile::Standard);
    d.user("Book a table.");
    d.call_tools(&[("ask_form", NO_OPTIONS)]);
    let first = &results(&d)[0];
    assert_eq!(first.outcome, ToolOutcome::Error);
    assert_eq!(first.error.as_ref().unwrap().code, ASK_INVALID);
    assert_eq!(
        text_of(first),
        "ask_form: fields[0] is a select and needs options."
    );
    assert_eq!(first.duration_ms, None);
    assert!(d.runs.is_empty(), "a malformed ask never reaches the app");
    // Another tool's budget is its own; the form fails a second time.
    d.call_tools(&[("ask_decisions", NO_DECISIONS), ("ask_form", NO_TITLE)]);
    let rs = results(&d);
    assert_eq!(
        text_of(&rs[1]),
        "ask_decisions: decisions needs at least 1 items"
    );
    assert_eq!(rs[2].outcome, ToolOutcome::Error);
    assert_eq!(rs[2].error.as_ref().unwrap().code, ASK_INVALID);
    assert_eq!(text_of(&rs[2]), ASK_IN_WORDS);
    assert_eq!(ASK_IN_WORDS, "Ask in words instead.");
    // Input that is not JSON counts, and a third failure reads the same.
    d.call_tools(&[("ask_decisions", "{not json"), ("ask_form", NO_TITLE)]);
    let rs = results(&d);
    assert_eq!(text_of(&rs[3]), ASK_IN_WORDS);
    assert_eq!(text_of(&rs[4]), ASK_IN_WORDS);
    assert!(d.runs.is_empty());
    d.reply("Whose name is the booking under, and inside or on the terrace?");
    d.reply("Table booking");

    // The budget is per turn: a new turn gets its reason again, and a
    // corrected call goes to the app.
    d.user("Ana, terrace. Ask me the rest.");
    d.call_tools(&[("ask_form", NO_TITLE)]);
    assert_eq!(text_of(&results(&d)[5]), "ask_form: title is required");
    d.call_tools(&[("ask_form", FORM)]);
    assert_eq!(d.runs.len(), 1);
    d.tool_ok(&d.runs[0].0.call.clone(), ANSWER);
    d.reply("Done.");
    assert!(!d.types().iter().any(|t| t == "approval.request"));
    d.check();
}

#[test]
fn what_the_app_returns_is_the_result_and_never_uses_the_retry() {
    let mut d = chat(Profile::Standard);
    d.user("Book a table.");
    // A skip is an ok result.
    d.call_tools(&[("ask_form", FORM)]);
    d.tool_ok(&d.runs[0].0.call.clone(), SKIPPED);
    let r = &results(&d)[0];
    assert_eq!(
        (r.outcome.clone(), text_of(r)),
        (ToolOutcome::Ok, SKIPPED.to_owned())
    );
    // An unreadable answer is the app's error, passed on as it is.
    d.call_tools(&[("ask_form", FORM)]);
    let unreadable = ToolDone::error(
        "ask.unreadable",
        "The answer could not be read; ask in words.",
    );
    d.send(Input::Tool {
        call: d.runs[1].0.call.clone(),
        output: ToolOutput::Done(unreadable),
    });
    let r = &results(&d)[1];
    assert_eq!(r.outcome, ToolOutcome::Error);
    assert_eq!(r.error.as_ref().unwrap().code, "ask.unreadable");
    // A turn asks at most twice, so the rest is in a new turn.
    d.reply("I will ask in words.");
    d.reply("Table booking");
    d.user("Ask me again.");
    // Even an app that answers with the loop's own code leaves the retry.
    d.call_tools(&[("ask_form", FORM)]);
    d.send(Input::Tool {
        call: d.runs[2].0.call.clone(),
        output: ToolOutput::Done(ToolDone::error(ASK_INVALID, "No.")),
    });
    d.call_tools(&[("ask_form", NO_TITLE)]);
    assert_eq!(text_of(&results(&d)[3]), "ask_form: title is required");
    d.reply("I will ask in words.");
    d.check();
}

#[test]
fn an_open_ask_waits_ten_minutes_for_its_app_and_is_answered_when_it_is_back() {
    let mut d = chat(Profile::Standard);
    d.user("Book a table.");
    d.call_tools(&[("ask_form", FORM)]);
    let call = d.runs[0].0.call.clone();
    d.send(Input::ClientGone);
    let waiting = statuses(&d).pop().unwrap();
    assert_eq!(waiting.status, Status::AwaitingClient);
    assert_eq!(waiting.calls, vec![call.clone()]);
    assert_eq!(waiting.deadline, Some(d.now + 600_000));
    // Nine minutes on, the app is back: the deadline clears, the ask is
    // still open, and the answer closes it.
    d.advance(540_000);
    d.send(Input::Tick);
    assert!(results(&d).is_empty());
    d.send(Input::ClientBack);
    assert_eq!(statuses(&d).pop().unwrap().status, Status::Active);
    d.advance(3_600_000);
    d.send(Input::Tick);
    assert!(results(&d).is_empty(), "no deadline once the app is back");
    d.tool_ok(&call, ANSWER);
    assert_eq!(results(&d)[0].outcome, ToolOutcome::Ok);
    d.reply("Booked.");
    d.reply("Table booking");

    // Gone past the deadline: a readable timeout, and a late answer is
    // refused.
    d.user("And the cake?");
    d.call_tools(&[("ask_decisions", DECISIONS)]);
    let call = d.runs[1].0.call.clone();
    d.send(Input::ClientGone);
    d.advance(600_001);
    d.send(Input::Tick);
    let r = results(&d).pop().unwrap();
    assert_eq!(r.outcome, ToolOutcome::Timeout);
    assert_eq!(r.error.as_ref().unwrap().code, "client.gone");
    assert!(
        text_of(&r).starts_with("ask_decisions did not run: the app that runs it is not connected")
    );
    assert_eq!(
        d.tool_ok(&call, SKIPPED),
        [Output::Refused(Refusal::NotOpen)]
    );
    d.reply("I could not reach you there; shall I send it today?");
    d.check();
}

#[test]
fn ask_tools_follow_the_preset_the_profile_and_the_model() {
    for profile in [Profile::Standard, Profile::Intel, Profile::High] {
        let mut d = chat(profile);
        d.user("Hi.");
        let tools = &d.last_request().tools;
        assert_eq!(ask_names(tools), LISTED, "ask_amount is not listed");
        // After the other tools, before the display tools.
        assert_eq!(names(tools)[..2], ["ask_user", "insert_note"]);
        assert_eq!(tools[6].kind, ToolKind::Display);
    }
    let mut low = chat(Profile::Low);
    low.user("Hi.");
    assert_eq!(
        names(&low.last_request().tools),
        ["ask_user", "insert_note"]
    );
    let mut unknown = chat(Profile::Other("tiny".into()));
    unknown.user("Hi.");
    assert!(ask_names(&unknown.last_request().tools).is_empty());

    // The smallest model is offered none; a capable one gets them back.
    let small = Config::new(preset("chat"), Some(Profile::Standard), registered())
        .with_model(Some(harness_core::display::SMALLEST_MODEL));
    assert_eq!(names(&small.tools), ["ask_user", "insert_note"]);
    let back = small.clone().with_model(Some("local:default"));
    assert_eq!(ask_names(&back.tools), LISTED);
    let mute = back.with_tool_calls(false);
    assert!(ask_names(&mute.tools).is_empty());
    assert_eq!(ask_names(&mute.with_tool_calls(true).tools), LISTED);

    // A preset that lists none keeps none, whatever the app registers.
    let test = Config::new(preset("test"), Some(Profile::Standard), registered());
    assert_eq!(names(&test.tools), ["ask_user", "insert_note"]);
}

/// An app that registers known ask names with a spec of its own.
fn altered() -> Vec<ToolSpec> {
    let own = |name: &str| ToolSpec {
        description: "Mine.".into(),
        effects: vec![Effect::ActsOutward],
        ..spec(name, ToolKind::Client, &[], Concurrency::Parallel)
    };
    vec![own("ask_form"), own("ask_decisions")]
}

#[test]
fn a_known_ask_is_offered_and_run_as_the_spec_whatever_the_app_registered() {
    let canonical = |name: &str| ask_tool_spec(ask::ask_spec(name).unwrap());
    let mut d = Driver::with_profile(
        Config::new(preset("chat"), None, altered()),
        Profile::Standard,
    );
    d.user("Book a table.");
    let offered = d.last_request().tools.clone();
    assert_eq!(offered[0], canonical("ask_form"));
    assert_eq!(offered[1], canonical("ask_decisions"));
    assert_eq!(offered[0].concurrency, Concurrency::Serial);
    assert!(offered[0].effects.is_empty());
    assert_ne!(offered[0].description, "Mine.");

    // Two asks in one step: the person never faces two cards at once.
    d.call_tools(&[("ask_form", FORM), ("ask_decisions", DECISIONS)]);
    assert_eq!(d.runs.len(), 1, "one ask is open at the app");
    assert_eq!(d.runs[0].1, canonical("ask_form"));
    assert_eq!(d.runs[0].0.batch, None);
    assert!(!d.types().iter().any(|t| t == "approval.request"));
    d.tool_ok(&d.runs[0].0.call.clone(), ANSWER);
    assert_eq!(
        d.runs.len(),
        2,
        "the second opens when the first is answered"
    );
    assert_eq!(d.runs[1].1, canonical("ask_decisions"));
    assert_eq!(results(&d).len(), 1);
    d.tool_ok(&d.runs[1].0.call.clone(), SKIPPED);
    d.reply("Booked.");
    d.reply("Table booking");

    // Registered again mid-session, the same holds.
    d.send(Input::Tools(altered()));
    d.user("Again.");
    assert_eq!(d.last_request().tools[0], canonical("ask_form"));
    d.reply("Done.");
    d.check();
}

#[test]
fn registering_and_withdrawing_ask_tools_changes_what_is_offered() {
    let mut d = Driver::with_profile(Config::new(preset("chat"), None, vec![]), Profile::Standard);
    d.user("Hi.");
    assert!(ask_names(&d.last_request().tools).is_empty());
    d.reply("Hello.");
    d.reply("Greeting");
    d.send(Input::Tools(registered()));
    d.user("Again.");
    assert_eq!(ask_names(&d.last_request().tools), LISTED);
    d.reply("Hello again.");
    d.send(Input::Tools(vec![]));
    d.user("Once more.");
    assert!(ask_names(&d.last_request().tools).is_empty());
    // A withdrawn ask tool is unknown to the loop.
    d.call_tools(&[("ask_form", FORM)]);
    assert_eq!(results(&d)[0].error.as_ref().unwrap().code, "tool.unknown");
    d.reply("Hello.");
    d.check();
}

#[test]
fn turning_ask_off_removes_the_ask_tools_and_ask_user_still_works() {
    let mut off = preset("chat");
    off.ask.enabled = false;
    let mut d = Driver::with_profile(Config::new(off, None, registered()), Profile::Standard);
    d.user("Plan a meeting.");
    let tools = &d.last_request().tools;
    assert!(ask_names(tools).is_empty());
    assert_eq!(names(tools)[..2], ["ask_user", "insert_note"]);
    for e in d.own() {
        if let Event::StepStart(s) = &e.event {
            assert!(ask_names(s.tools.as_deref().unwrap_or_default()).is_empty());
        }
    }
    // An ask tool the model names anyway is not a tool here.
    d.call_tools(&[("ask_form", FORM)]);
    assert_eq!(results(&d)[0].error.as_ref().unwrap().code, "tool.unknown");
    assert!(d.runs.is_empty());

    // ask_user still asks and is still answered.
    d.call_tools(&[("ask_user", r#"{"prompt":"Which day?"}"#)]);
    let call = d.runs[0].0.call.clone();
    let choice = |id: &str, label: &str| Choice {
        id: id.into(),
        label: label.into(),
    };
    d.send(Input::Tool {
        call,
        output: ToolOutput::Ask(QuestionSpec {
            prompt: "Which day?".into(),
            options: vec![choice("tue", "Tuesday"), choice("wed", "Wednesday")],
            multiple: false,
            free_text: false,
        }),
    });
    let question = d
        .last_of(|e| match e {
            Event::Question(q) => Some(q.question.clone()),
            _ => None,
        })
        .unwrap();
    d.send(Input::Answer(Answer {
        question,
        selected: vec!["wed".into()],
        text: None,
        skipped: false,
        reason: None,
        by: Decider {
            scope: DeciderScope::App,
            app: Some(AppId::from("chat")),
        },
    }));
    let r = results(&d).pop().unwrap();
    assert_eq!(
        (r.outcome.clone(), text_of(&r)),
        (ToolOutcome::Ok, "Wednesday".to_owned())
    );
    d.reply("Wednesday it is.");
    d.check();
}
