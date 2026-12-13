// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The widget tier: a preset's `[display] found` and `[ask] found` are not
//! offered until the model asks for one with `find_widget`; then that one
//! is offered for the rest of the turn, one at a time. And the preset's
//! per-turn limits, which may only tighten (`docs/components.md`).

mod common;
use common::*;
use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::components::Components;
use harness_core::*;
use harness_log::ModelStop;
use harness_loop::*;
use harness_preset::Preset;

const CARDS: &str =
    r#"{"cards":[{"title":"A"},{"title":"B"},{"title":"C"}],"fallback_text":"A, B or C."}"#;
const TABLE: &str = r#"{"columns": [{"title": "City"}, {"title": "Rain", "numeric": true}], "rows": [["Lisbon", "774"], ["Porto", "1,254"]], "fallback_text": "Lisbon 774, Porto 1,254."}"#;

fn tiered() -> Preset {
    let mut p = preset("chat");
    p.display.found = vec!["show_cards".into(), "show_recommendation".into()];
    p.ask.found = vec!["ask_review".into()];
    p
}

fn registered() -> Vec<ToolSpec> {
    ASK_SPECS.iter().map(ask_tool_spec).collect()
}

fn driver(p: Preset, set: Option<Components>) -> Driver {
    let cfg = Config::new(p, None, registered()).with_components(set);
    Driver::with(cfg)
}

fn names(d: &Driver) -> Vec<String> {
    d.last_request()
        .tools
        .iter()
        .map(|t| t.name.clone())
        .collect()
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

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

fn text_of(r: &ToolResult) -> String {
    r.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_tier_is_offered_through_find_widget_only() {
    let mut d = driver(tiered(), None);
    d.user("Show me some options.");
    let offered = names(&d);
    assert!(offered.contains(&FIND_WIDGET.to_owned()), "{offered:?}");
    for hidden in ["show_cards", "show_recommendation", "ask_review"] {
        assert!(
            !offered.contains(&hidden.to_owned()),
            "{hidden} is not offered yet"
        );
    }
    let find = d
        .last_request()
        .tools
        .iter()
        .find(|t| t.name == FIND_WIDGET)
        .unwrap();
    let choices = find
        .input_schema
        .get("properties")
        .and_then(|p| p.get("name"));
    let list = serde_json::to_string(&choices.and_then(|n| n.get("enum"))).unwrap();
    assert_eq!(list, r#"["show_cards","show_recommendation","ask_review"]"#);
    // Called before it is found, a widget of the tier is unknown.
    d.call_tools(&[("show_cards", CARDS)]);
    assert_eq!(code(&results(&d)[0]), Some("tool.unknown"));
    d.call_tools(&[(FIND_WIDGET, r#"{"name":"show_cards"}"#)]);
    let found = &results(&d)[1];
    assert_eq!(found.outcome, ToolOutcome::Ok);
    assert!(text_of(found).contains("show_cards"));
    assert!(names(&d).contains(&"show_cards".to_owned()), "offered now");
    d.call_tools(&[("show_cards", CARDS)]);
    assert_eq!(results(&d)[2].display, Some(DisplayOutcome::Shown));
    assert!(
        names(&d).contains(&"show_cards".to_owned()),
        "for the rest of the turn"
    );
    d.reply("Here are three.");
    d.reply("Options");
    d.user("Thanks.");
    assert!(
        !names(&d).contains(&"show_cards".to_owned()),
        "not in the next turn"
    );
    d.reply("Any time.");
    d.check();
}

#[test]
fn one_widget_of_the_tier_at_a_time() {
    let mut d = driver(tiered(), None);
    d.user("Draft it and show me.");
    d.call_tools(&[(FIND_WIDGET, r#"{"name":"show_cards"}"#)]);
    d.call_tools(&[(FIND_WIDGET, r#"{"name":"ask_review"}"#)]);
    let offered = names(&d);
    assert!(offered.contains(&"ask_review".to_owned()));
    assert!(!offered.contains(&"show_cards".to_owned()), "replaced");
    d.reply("Ready.");
    d.check();
}

#[test]
fn an_unknown_widget_is_refused_and_finds_nothing() {
    let mut d = driver(tiered(), None);
    d.user("Map it.");
    let before = names(&d);
    d.call_tools(&[(FIND_WIDGET, r#"{"name":"show_map"}"#)]);
    let r = &results(&d)[0];
    assert_eq!(code(r), Some("widget.unknown"));
    assert!(
        text_of(r).contains("show_cards"),
        "it names what can be found: {}",
        text_of(r)
    );
    assert_eq!(names(&d), before);
    d.reply("In words, then.");
    d.check();
}

#[test]
fn the_apps_set_narrows_the_tier_and_with_none_left_nothing_is_offered() {
    let set = Components {
        show: vec!["show_table".into(), "show_cards".into()],
        ..Components::default()
    };
    let mut d = driver(tiered(), Some(set));
    d.user("Hi.");
    let find = d
        .last_request()
        .tools
        .iter()
        .find(|t| t.name == FIND_WIDGET)
        .cloned();
    let list = find.map(|f| serde_json::to_string(&f.input_schema).unwrap());
    assert!(list
        .as_deref()
        .is_some_and(|l| l.contains("show_cards") && !l.contains("ask_review")));
    d.reply("Hello.");
    let only_core = Components {
        show: vec!["show_table".into()],
        ..Components::default()
    };
    let mut d = driver(tiered(), Some(only_core));
    d.user("Hi.");
    assert!(!names(&d).contains(&FIND_WIDGET.to_owned()));
    // And a preset with no tier offers no find_widget.
    let mut d = driver(preset("chat"), None);
    d.user("Hi.");
    assert!(!names(&d).contains(&FIND_WIDGET.to_owned()));
}

#[test]
fn a_tighter_display_limit_says_its_number() {
    let mut p = preset("chat");
    p.display.max_per_turn = Some(1);
    let mut d = driver(p, None);
    d.user("Two tables.");
    d.call_tools(&[("show_table", TABLE), ("show_table", TABLE)]);
    let r = results(&d);
    assert_eq!(r[0].display, Some(DisplayOutcome::Shown));
    assert_eq!(code(&r[1]), Some(DISPLAY_LIMIT));
    assert_eq!(
        text_of(&r[1]),
        "This turn already shows 1 component, so this one is shown as its text. Say the rest in words."
    );
    d.done(ModelStop::End);
    d.check();
}

#[test]
fn a_tighter_ask_limit_refuses_the_second_ask() {
    let mut p = preset("chat");
    p.ask.max_per_turn = Some(1);
    let mut d = driver(p, None);
    d.user("Ask me twice.");
    let period = r#"{"label":"When?","today":"2026-11-15"}"#;
    d.call_tools(&[("ask_period", period)]);
    let first = d.runs[0].0.call.clone();
    d.tool_ok(
        &first,
        r#"{"answered":true,"values":{"start":"2026-12-14"}}"#,
    );
    d.call_tools(&[("ask_period", period)]);
    let r = results(&d);
    assert_eq!(code(&r[1]), Some(ASK_LIMIT));
    d.reply("I will ask in words.");
    d.check();
}
