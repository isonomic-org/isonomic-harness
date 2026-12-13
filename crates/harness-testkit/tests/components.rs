// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The components fixture: the committed file, the offered set and its
//! catalog, and every call against the turn rule, the validators and the
//! answer schemas (`docs/components.md`).

use harness_core::components::{self, pick, Kind, Pick, TurnUse};
use harness_core::*;
use harness_testkit::fixtures;
use harness_testkit::schema_check;
use std::collections::BTreeMap;

const COMMITTED: &str = include_str!("../../../fixtures/components.jsonl");

fn events() -> Vec<SessionEvent> {
    fixtures::components().events
}

#[test]
fn the_committed_file_matches_the_generator() {
    assert!(COMMITTED == fixtures::components().jsonl());
}

#[test]
fn the_start_records_the_set_and_the_system_text_ends_with_its_catalog() {
    let events = events();
    let start = events.iter().find_map(|e| match &e.event {
        Event::SessionStart(s) => s.components.clone(),
        _ => None,
    });
    let set = start.expect("components on session.start");
    assert_eq!(set.check(), Ok(()));
    let catalog = set.catalog_text().expect("a catalog");
    let system = events.iter().find_map(|e| match &e.event {
        Event::System(s) if s.origin == SystemOrigin::Preset => Some(s.text.clone()),
        _ => None,
    });
    let system = system.expect("system(preset)");
    assert!(system.ends_with(&format!("\n\n{catalog}")), "{system}");
    // Of the components, only those in the set are offered.
    let offered: Vec<ToolSpec> = events
        .iter()
        .find_map(|e| match &e.event {
            Event::StepStart(s) => s.tools.clone(),
            _ => None,
        })
        .expect("the first step offers tools");
    let shows: Vec<&str> = offered
        .iter()
        .filter(|t| t.kind == ToolKind::Display)
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(shows, set.show);
    let asks: Vec<&str> = offered
        .iter()
        .filter(|t| t.kind == ToolKind::Client && ask::ask_spec(&t.name).is_some())
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(asks, set.ask);
}

#[test]
fn every_call_follows_the_turn_rule() {
    let events = events();
    let mut calls: BTreeMap<CallId, ToolCall> = BTreeMap::new();
    let mut used = TurnUse::default();
    let (mut limited_shows, mut limited_asks) = (0, 0);
    for e in &events {
        match &e.event {
            Event::TurnStart(_) => used = TurnUse::default(),
            Event::ToolCall(c) => {
                calls.insert(c.call.clone(), c.clone());
            }
            Event::ToolResult(r) => {
                let c = &calls[&r.call];
                let code = r.error.as_ref().map(|x| x.code.as_str());
                if c.kind == ToolKind::Display {
                    match pick(Kind::Show, used) {
                        Pick::Go => {
                            assert_ne!(code, Some(components::DISPLAY_LIMIT));
                            assert_eq!(display::validate(&c.tool, &c.input), Ok(()));
                            assert_eq!(r.display, Some(DisplayOutcome::Shown));
                        }
                        Pick::Limit {
                            code: want,
                            message,
                        } => {
                            assert_eq!(code, Some(want), "{}", c.call);
                            let (message, display) = match components::has_fallback_text(&c.input) {
                                true => (message, Some(DisplayOutcome::Fallback)),
                                false => (components::NOT_SHOWN_LIMIT.to_owned(), None),
                            };
                            assert_eq!(r.error.as_ref().unwrap().message, message);
                            assert_eq!(r.display, display);
                            assert_eq!(r.duration_ms, None);
                            limited_shows += 1;
                        }
                    }
                    used.shows += 1;
                } else if ask::ask_spec(&c.tool).is_some() {
                    assert_eq!(ask::validate(&c.tool, &c.input), Ok(()), "{}", c.call);
                    match pick(Kind::Ask, used) {
                        Pick::Go => {
                            assert!(r.duration_ms.is_some(), "it reached the app");
                            let answer: Value = match &r.content[..] {
                                [Block::Text { text }] => serde_json::from_str(text).unwrap(),
                                other => panic!("{other:?}"),
                            };
                            assert_eq!(ask::validate_answer(&c.tool, &answer), Ok(()));
                            used.asks += 1;
                        }
                        Pick::Limit {
                            code: want,
                            message,
                        } => {
                            assert_eq!(code, Some(want), "{}", c.call);
                            assert_eq!(r.error.as_ref().unwrap().message, message);
                            assert_eq!(r.duration_ms, None, "the loop's own refusal");
                            limited_asks += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    assert_eq!((limited_shows, limited_asks), (1, 1));
}

#[test]
fn the_schema_holds_the_set_to_its_bounds() {
    let schema: serde_json::Value = serde_json::from_str(JSON_SCHEMA).unwrap();
    let line = |components: &str| -> serde_json::Value {
        serde_json::from_str(&format!(
            r#"{{"session":"ses_1","seq":1,"at":1,"type":"session.start","class":"interactive","app":"chat","principal":{{"kind":"user"}},"preset":{{"id":"chat","version":8}},"components":{components}}}"#
        ))
        .unwrap()
    };
    let ok = |c: &str| schema_check::check(&schema, &line(c)).is_ok();
    assert!(ok(r#"{}"#));
    assert!(ok(
        r#"{"show":["show_table"],"ask":["ask_form"],"catalog":"Use a table."}"#
    ));
    // Names the build does not know are the reader's to keep.
    assert!(ok(r#"{"show":["show_cards"]}"#));
    // Up to 16 names a list: the core names and the widgets of the tier.
    let names = |n: usize| {
        (0..n)
            .map(|i| format!("\"a{i}\""))
            .collect::<Vec<_>>()
            .join(",")
    };
    assert!(ok(&format!(r#"{{"ask":[{}]}}"#, names(16))));
    assert!(!ok(&format!(r#"{{"ask":[{}]}}"#, names(17))));
    assert!(!ok(r#"{"catalog":""}"#));
    let long = format!(r#"{{"catalog":"{}"}}"#, "a".repeat(4097));
    assert!(!ok(&long));
    assert!(!ok(r#"{"show":"show_table"}"#));
}
