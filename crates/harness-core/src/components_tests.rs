// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn set(show: &[&str], ask: &[&str]) -> Components {
    Components {
        show: names(show),
        ask: names(ask),
        catalog: None,
        batch: false,
    }
}

#[test]
fn a_set_of_known_names_within_the_caps_is_taken() {
    assert_eq!(Components::default().check(), Ok(()));
    let all_shows = crate::display::DISPLAY_SPECS.iter().map(|s| s.name);
    let all_asks = crate::ask::ASK_SPECS.iter().map(|s| s.name);
    let full = set(
        &all_shows.collect::<Vec<_>>(),
        &all_asks.collect::<Vec<_>>(),
    );
    // The widget tier does not count toward the caps.
    assert!(full.show.len() > MAX_SHOWS || full.ask.len() > MAX_ASKS);
    assert_eq!(full.check(), Ok(()));
}

#[test]
fn the_caps_count_core_components_only() {
    use crate::display::{Tier, DISPLAY_SPECS};
    let core: Vec<&str> = DISPLAY_SPECS
        .iter()
        .filter(|s| s.tier == Tier::Core)
        .map(|s| s.name)
        .collect();
    assert!(core.len() <= MAX_SHOWS);
    let mut with_tier = core.clone();
    with_tier.extend(["show_cards", "show_recommendation"]);
    assert_eq!(set(&with_tier, &["ask_review"]).check(), Ok(()));
}

#[test]
fn unknown_names_duplicates_and_engine_tools_are_refused() {
    let cases = [
        (
            set(&["show_map"], &[]),
            "show[0]: \"show_map\" is not a show component.",
        ),
        (
            set(&["ask_form"], &[]),
            "show[0]: \"ask_form\" is not a show component.",
        ),
        (
            set(&[], &["ask_user"]),
            "ask[0]: \"ask_user\" is not an ask component.",
        ),
        (
            set(&[], &["show_table"]),
            "ask[0]: \"show_table\" is not an ask component.",
        ),
        (
            set(&["show_table", "show_table"], &[]),
            "show[1]: \"show_table\" is listed twice.",
        ),
        (
            set(&[], &["ask_form", "ask_period", "ask_form"]),
            "ask[2]: \"ask_form\" is listed twice.",
        ),
    ];
    for (c, want) in cases {
        assert_eq!(c.check(), Err(want.to_string()), "{c:?}");
    }
    let long = "x".repeat(500);
    let err = set(&[long.as_str()], &[]).check().unwrap_err();
    assert!(
        err.len() < 80,
        "a refusal quotes at most 40 characters: {err}"
    );
}

#[test]
fn the_caps_are_five_shows_and_five_asks() {
    assert_eq!((MAX_SHOWS, MAX_ASKS), (5, 5));
    assert_eq!(MAX_SHOWS, crate::offer::MAX_DISPLAY_TOOLS);
}

#[test]
fn the_catalog_is_plain_text_of_at_most_4096_bytes() {
    let with = |text: &str| Components {
        catalog: Some(text.to_string()),
        ..Components::default()
    };
    assert_eq!(with("Use show_table for 3 or more items.").check(), Ok(()));
    assert_eq!(with(&"a".repeat(CATALOG_MAX)).check(), Ok(()));
    assert_eq!(with("Line one.\n\tLine two.").check(), Ok(()));
    assert_eq!(
        with(&"a".repeat(CATALOG_MAX + 1)).check(),
        Err("The catalog takes 4097 bytes, more than the 4096 allowed.".into())
    );
    // Bytes, not characters: 1366 three-byte characters are 4098 bytes.
    assert!(with(&"\u{20ac}".repeat(1366)).check().is_err());
    assert_eq!(with("  \n ").check(), Err("The catalog is blank.".into()));
    assert_eq!(
        with("Rules\u{1b}[2J").check(),
        Err("The catalog holds a control character.".into())
    );
    assert_eq!(with("\n Rules.\n").catalog_text(), Some("Rules."));
    assert_eq!(Components::default().catalog_text(), None);
}

#[test]
fn the_offer_is_the_presets_order_narrowed_by_the_apps_set() {
    let preset = names(&["show_table", "show_steps", "show_metrics", "show_chart"]);
    assert_eq!(offered(&preset, None), preset, "no set: the preset's");
    let app = names(&["show_chart", "show_table", "show_map"]);
    assert_eq!(
        offered(&preset, Some(&app)),
        names(&["show_table", "show_chart"]),
        "the preset's order; a name the preset does not list is not offered"
    );
    assert!(offered(&preset, Some(&[])).is_empty(), "an empty set: none");
    assert!(offered(&[], Some(&app)).is_empty());
}

#[test]
fn a_turn_shows_at_most_three_and_asks_at_most_twice() {
    let used = |shows, asks| TurnUse { shows, asks };
    assert_eq!((SHOWS_PER_TURN, ASKS_PER_TURN), (3, 2));
    for shows in 0..SHOWS_PER_TURN {
        assert_eq!(pick(Kind::Show, used(shows, 9)), Pick::Go);
    }
    for asks in 0..ASKS_PER_TURN {
        assert_eq!(pick(Kind::Ask, used(9, asks)), Pick::Go);
    }
    let over_show = Pick::Limit {
        code: DISPLAY_LIMIT,
        message: SHOWN_AS_TEXT_LIMIT.into(),
    };
    assert_eq!(pick(Kind::Show, used(3, 0)), over_show);
    assert_eq!(pick(Kind::Show, used(7, 0)), over_show);
    let over_ask = Pick::Limit {
        code: ASK_LIMIT,
        message: ASK_IN_WORDS.into(),
    };
    assert_eq!(pick(Kind::Ask, used(0, 2)), over_ask);
    assert!(SHOWN_AS_TEXT_LIMIT.contains(&SHOWS_PER_TURN.to_string()));
}

#[test]
fn a_fallback_text_is_a_string_that_is_not_blank() {
    let has = |s: &str| has_fallback_text(&serde_json::from_str(s).unwrap());
    assert!(has(r#"{"fallback_text": "Kite 13: 999"}"#));
    assert!(!has(r#"{"fallback_text": "  \n"}"#), "blank");
    assert!(!has(r#"{"fallback_text": ""}"#));
    assert!(!has(r#"{"fallback_text": 3}"#), "not a string");
    assert!(!has(r#"{"rows": []}"#), "none");
    assert!(!has("null"));
    assert!(NOT_SHOWN_LIMIT.contains(&SHOWS_PER_TURN.to_string()));
}

#[test]
fn a_preset_may_only_tighten_the_turn_limits_and_the_text_says_the_number() {
    let used = |shows, asks| TurnUse { shows, asks };
    assert_eq!(TurnLimits::tightened(None, None), TurnLimits::default());
    let t = TurnLimits::tightened(Some(1), Some(9));
    assert_eq!((t.shows, t.asks), (1, ASKS_PER_TURN));
    assert_eq!(TurnLimits::tightened(Some(0), None).shows, 1);
    assert_eq!(shown_as_text(SHOWS_PER_TURN), SHOWN_AS_TEXT_LIMIT);
    assert_eq!(not_shown(SHOWS_PER_TURN), NOT_SHOWN_LIMIT);
    let over = pick_within(Kind::Show, used(1, 0), t);
    assert_eq!(
        over,
        Pick::Limit {
            code: DISPLAY_LIMIT,
            message: "This turn already shows 1 component, so this one is shown as its text. \
                      Say the rest in words."
                .into(),
        }
    );
    assert_eq!(pick_within(Kind::Ask, used(0, 1), t), Pick::Go);
}
