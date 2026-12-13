// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The widget tier and the per-turn limits in a preset: `[display] found`
//! and `[ask] found` name widgets of the tier only, `tools` names core
//! widgets only, and `max_per_turn` may only tighten the harness's limits.

use harness_preset::*;

fn errors(text: &str) -> Vec<(String, String)> {
    parse(text)
        .diagnostics
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| (d.path, d.message))
        .collect()
}

const HEAD: &str = "id = \"x\"\nversion = 1\n";

#[test]
fn found_lists_take_widgets_of_the_tier() {
    let text = format!(
        "{HEAD}[display]\ntools = [\"show_table\"]\nfound = [\"show_cards\", \"show_recommendation\"]\n[ask]\nfound = [\"ask_review\"]\n"
    );
    let p = parse(&text);
    assert!(!p.has_errors(), "{:?}", p.diagnostics);
    let p = p.preset.unwrap();
    assert_eq!(p.display.found, ["show_cards", "show_recommendation"]);
    assert_eq!(p.ask.found, ["ask_review"]);
    assert_eq!((p.display.max_per_turn, p.ask.max_per_turn), (None, None));
}

#[test]
fn each_list_refuses_the_other_tier_and_unknown_names() {
    let text = format!(
        "{HEAD}[display]\ntools = [\"show_cards\"]\nfound = [\"show_table\", \"show_map\"]\n[ask]\ntools = [\"ask_review\"]\nfound = [\"ask_form\"]\n"
    );
    assert_eq!(
        errors(&text),
        [
            (
                "display.tools[0]".to_owned(),
                "\"show_cards\" is in the widget tier: list it in display.found".to_owned()
            ),
            (
                "display.found[0]".to_owned(),
                "\"show_table\" is not in the widget tier: list it in display.tools".to_owned()
            ),
            (
                "display.found[1]".to_owned(),
                "\"show_map\" is not a display widget".to_owned()
            ),
            (
                "ask.tools[0]".to_owned(),
                "\"ask_review\" is in the widget tier: list it in ask.found".to_owned()
            ),
            (
                "ask.found[0]".to_owned(),
                "\"ask_form\" is not in the widget tier: list it in ask.tools".to_owned()
            ),
        ]
    );
}

#[test]
fn per_turn_limits_may_only_tighten() {
    let with = |d: u32, a: u32| {
        format!("{HEAD}[display]\nmax_per_turn = {d}\n[ask]\nmax_per_turn = {a}\n")
    };
    let p = parse(&with(1, 1)).preset.unwrap();
    assert_eq!(
        (p.display.max_per_turn, p.ask.max_per_turn),
        (Some(1), Some(1))
    );
    assert!(errors(&with(3, 2)).is_empty());
    assert_eq!(
        errors(&with(4, 0)),
        [
            (
                "display.max_per_turn".to_owned(),
                "is 4; it may be 1 to 3".to_owned()
            ),
            (
                "ask.max_per_turn".to_owned(),
                "is 0; it may be 1 to 2".to_owned()
            ),
        ]
    );
}

#[test]
fn the_chat_preset_names_no_widget_of_the_tier_yet() {
    let p = builtin("chat").unwrap().1.preset.unwrap();
    assert!(p.display.found.is_empty() && p.ask.found.is_empty());
}
