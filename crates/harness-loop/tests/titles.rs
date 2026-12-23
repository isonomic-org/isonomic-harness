// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Titles: what a title step's reply is cleaned to.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;
use harness_preset::builtin;

fn titles(d: &Driver) -> Vec<(TitleSource, String)> {
    let own = d.own();
    let titles = own.iter().filter_map(|e| match &e.event {
        Event::Title(t) => Some((t.source.clone(), t.title.clone())),
        _ => None,
    });
    titles.collect()
}

/// A session whose title step is running.
fn at_title(said: &str) -> Driver {
    let mut d = Driver::new(vec![]);
    d.user(said);
    d.reply("Gladly. When do you leave?");
    assert!(d.s.running(), "the title step runs");
    d
}

/// What a title step's reply becomes: cleaned, cut at a word, or the
/// opening words of the first message when it holds no title.
#[test]
fn title_cleaner_cases() {
    let said = "Help me plan a short trip to Lisbon, in spring.";
    let own = "Help me plan a short trip to Lisbon";
    let long = "Planning ".repeat(12);
    let cut = "Planning ".repeat(9);
    let unbroken = "x".repeat(100);
    let rows = [
        ("Trip to Lisbon", "Trip to Lisbon"),
        ("Title: \"Trip to Lisbon\"\nA plan.", "Trip to Lisbon"),
        (long.as_str(), cut.trim_end()),
        (unbroken.as_str(), &unbroken[..80]),
        ("<think>What would be a good title", own),
        ("\"\"", own),
        ("", own),
    ];
    for (reply, want) in rows {
        let mut d = at_title(said);
        if !reply.is_empty() {
            d.model(harness_log::ModelEvent::Text(reply.into()));
        }
        d.done(harness_log::ModelStop::End);
        let source = match want == own {
            true => TitleSource::Heuristic,
            false => TitleSource::Model,
        };
        assert_eq!(titles(&d), [(source, want.to_owned())], "{reply:?}");
        assert!(!d.s.running());
        d.check();
    }
}

#[test]
fn intel_auto_title_is_heuristic() {
    let chat = builtin("chat").unwrap().1.preset.unwrap();
    for (profile, asks) in [(Profile::Intel, false), (Profile::Standard, true)] {
        let mut d = Driver::with_profile(Config::new(chat.clone(), None, vec![]), profile);
        d.user("Help me plan a trip to Lisbon, please!");
        d.reply("Gladly.");
        assert_eq!(d.s.running(), asks, "a title step");
        if !asks {
            let own = "Help me plan a trip to Lisbon, please";
            assert_eq!(titles(&d), [(TitleSource::Heuristic, own.to_owned())]);
        }
        d.send(Input::Cancel);
        d.check();
    }
}

/// A title step is given up after its time: the queue does not wait for a
/// slow model.
#[test]
fn a_late_title_is_the_heuristic_one() {
    let mut d = at_title("Plan a trip.");
    d.user("And a second one.");
    let began = d.now - 100;
    let step = d.step();
    d.model(harness_log::ModelEvent::Text("Trip".into()));
    let start = d.s.events().iter().rev().find_map(|e| match &e.event {
        Event::StepStart(_) => Some(e.at),
        _ => None,
    });
    let start = start.unwrap();
    assert!(start <= began);
    d.tick_at(start + runtime::TITLE_WAIT_MS - 1);
    assert_eq!(titles(&d), []);
    let outs = d.tick_at(start + runtime::TITLE_WAIT_MS);
    assert!(outs.contains(&Output::CancelRequest(step.clone())));
    let own = (TitleSource::Heuristic, "Plan a trip".to_owned());
    assert_eq!(titles(&d), [own]);
    assert_ne!(d.step(), step, "the next message runs");
    let late = Input::Model {
        step,
        event: harness_log::ModelEvent::Text("Late".into()),
    };
    assert_eq!(d.send(late), []);
    d.reply("Sure.");
    d.check();
}

/// The person's own name, given while the title step runs, stays.
#[test]
fn a_rename_during_the_title_step_wins() {
    for reply in ["Trip to Lisbon", "\"\""] {
        let mut d = at_title("Plan a trip.");
        d.send(Input::Rename("Mine".into()));
        d.reply(reply);
        assert_eq!(titles(&d), [(TitleSource::User, "Mine".to_owned())]);
        d.check();
    }
}

// T-RUN-21-2
#[test]
fn title_ignores_thinking_block() {
    let mut d = Driver::new(vec![]);
    d.user("Help me plan a trip to Lisbon.");
    d.reply("Gladly. When do you leave?");
    assert!(d.s.running(), "the title step runs");
    d.reply("<think>about it</think> Trip to Lisbon");
    let title = d.last_of(|e| match e {
        Event::Title(t) => Some(t.clone()),
        _ => None,
    });
    let title = title.expect("a title");
    assert_eq!(title.title, "Trip to Lisbon");
    assert_eq!(title.source, TitleSource::Model);
    d.check();
}
