// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules a schema cannot state: unique ids, real dates, ranges in
//! order, and what an answer's `values` may hold.

use super::tests::{reason, v};
use super::*;

#[test]
fn a_typed_answer_or_the_plain_cards_text_never_neither_never_both() {
    let cases = [
        ("ask_time_slot", r#""start_minutes": 570"#, "start_minutes"),
        (
            "ask_period",
            r#""start": "2026-11-01", "end": "2026-11-30""#,
            "start and end",
        ),
        ("ask_amount", r#""value": 1250.5"#, "value"),
    ];
    let said = r#""text": "tomorrow at nine""#;
    for (name, typed, fields) in cases {
        let answer = |values: &str| {
            let text = format!(r#"{{"answered": true, "values": {{{values}}}}}"#);
            validate_answer(name, &v(&text)).map_err(|e| e.reason)
        };
        assert_eq!(answer(typed), Ok(()), "{name}");
        assert_eq!(answer(said), Ok(()), "{name}");
        assert_eq!(
            answer(""),
            Err(format!(
                "{name}: values needs {fields}, or text from the plain card"
            ))
        );
        assert_eq!(
            answer(&format!("{typed}, {said}")),
            Err(format!(
                "{name}: values holds either {fields} or text, not both"
            ))
        );
        // The text is bounded like every string.
        assert_eq!(
            answer(r#""text": """#),
            Err(format!("{name}: values.text must be at least 1 characters"))
        );
        let long = format!(r#""text": "{}""#, "a".repeat(2001));
        assert_eq!(
            answer(&long),
            Err(format!(
                "{name}: values.text is 2001 characters; at most 2000"
            ))
        );
        assert_eq!(
            answer(r#""other": 1"#),
            Err(format!(
                "{name}: values has a field \"other\" that is not allowed"
            ))
        );
    }
    // Half a period is not an answer, with or without text.
    let half = |values: &str| {
        let text = format!(r#"{{"answered": true, "values": {{{values}}}}}"#);
        validate_answer("ask_period", &v(&text)).unwrap_err().reason
    };
    assert_eq!(
        half(r#""start": "2026-11-01""#),
        "ask_period: values.end is required"
    );
    assert_eq!(
        half(r#""end": "2026-11-01", "text": "x""#),
        "ask_period: values holds either start and end or text, not both"
    );
    // A form field may be named text: its values stay open.
    assert_eq!(
        validate_answer(
            "ask_form",
            &v(r#"{"answered": true, "values": {"text": "x", "name": "Ana"}}"#)
        ),
        Ok(())
    );
}

#[test]
fn ranges_are_in_order() {
    let amount = |min: &str, max: &str, step: &str| {
        format!(
            r#"{{"label": "Budget", "min": {min}, "max": {max}, "step": {step}, "decimals": 0, "unit": "", "unit_position": "after"}}"#
        )
    };
    assert_eq!(validate("ask_amount", &v(&amount("0", "10", "1"))), Ok(()));
    assert_eq!(validate("ask_amount", &v(&amount("5", "5", "0.5"))), Ok(()));
    assert_eq!(
        validate("ask_amount", &v(&amount("-10", "-2", "1"))),
        Ok(())
    );
    assert_eq!(
        reason("ask_amount", &amount("10", "9.5", "1")),
        "ask_amount: min must not be above max."
    );
    for step in ["0", "0.0", "-1", "-0.5"] {
        assert_eq!(
            reason("ask_amount", &amount("0", "10", step)),
            "ask_amount: step must be above 0.",
            "{step}"
        );
    }

    let slot = |first: u32, last: u32, booked: &str| {
        format!(
            r#"{{"label": "Start", "first_hour": {first}, "last_hour": {last}, "step_minutes": 30, "length_minutes": 45, "booked_minutes": {booked}}}"#
        )
    };
    assert_eq!(validate("ask_time_slot", &v(&slot(9, 17, "[]"))), Ok(()));
    assert_eq!(validate("ask_time_slot", &v(&slot(9, 9, "[540]"))), Ok(()));
    assert_eq!(
        reason("ask_time_slot", &slot(17, 9, "[]")),
        "ask_time_slot: first_hour must not be after last_hour."
    );
    // Booked starts are minutes after midnight, within the day; they need
    // not sit on the step or between the hours.
    assert_eq!(
        validate("ask_time_slot", &v(&slot(9, 17, "[0, 545, 1439]"))),
        Ok(())
    );
    assert_eq!(
        reason("ask_time_slot", &slot(9, 17, "[600, 1440]")),
        "ask_time_slot: booked_minutes[1] must be at most 1439"
    );
    assert_eq!(
        reason("ask_time_slot", &slot(9, 17, "[-1]")),
        "ask_time_slot: booked_minutes[0] must be at least 0"
    );
    let old = slot(9, 17, "[]").replace("booked_minutes", "booked");
    assert_eq!(
        reason("ask_time_slot", &old),
        "ask_time_slot: booked_minutes is required"
    );

    let period = |earliest: &str, latest: &str| {
        format!(
            r#"{{"label": "When?", "today": "2026-11-29", "earliest": "{earliest}", "latest": "{latest}"}}"#
        )
    };
    assert_eq!(
        validate("ask_period", &v(&period("2026-11-01", "2026-12-31"))),
        Ok(())
    );
    assert_eq!(
        validate("ask_period", &v(&period("2026-11-29", "2026-11-29"))),
        Ok(())
    );
    assert_eq!(
        reason("ask_period", &period("2027-01-01", "2026-12-31")),
        "ask_period: earliest must not be after latest."
    );
}

#[test]
fn decision_ids_are_unique() {
    let two = |second: &str| {
        format!(
            r#"{{"decisions": [{{"id": "a", "title": "One?", "primary": "Yes", "secondary": "No"}}, {{"id": "{second}", "title": "Two?", "primary": "Yes", "secondary": "No"}}]}}"#
        )
    };
    assert_eq!(validate("ask_decisions", &v(&two("b"))), Ok(()));
    assert_eq!(
        reason("ask_decisions", &two("a")),
        "ask_decisions: decisions[1] repeats the id \"a\"."
    );
}

#[test]
fn period_dates_are_real_calendar_dates() {
    let call = |key: &str, date: &str| {
        let today = if key == "today" { date } else { "2026-11-29" };
        let mut text = format!(r#"{{"label": "When?", "today": "{today}""#);
        if key != "today" {
            text.push_str(&format!(r#", "{key}": "{date}""#));
        }
        text + "}"
    };
    for good in [
        "2026-11-29",
        "2028-02-29",
        "2000-02-29",
        "2026-12-31",
        "0001-01-01",
    ] {
        for key in ["today", "earliest", "latest"] {
            assert_eq!(
                validate("ask_period", &v(&call(key, good))),
                Ok(()),
                "{key} {good}"
            );
        }
    }
    let bad = [
        "aaaaaaaaaa",
        "2026-13-45",
        "11/29/2026",
        "29-11-2026",
        "2026-02-29",
        "1900-02-29",
        "2026-04-31",
        "2026-00-10",
        "2026-11-00",
        "2026/11/29",
        "+026-11-29",
        "2026-1--29",
    ];
    for date in bad {
        for key in ["today", "earliest", "latest"] {
            assert_eq!(
                reason("ask_period", &call(key, date)),
                format!(
                    "ask_period: {key} must be a real date written YYYY-MM-DD, such as 2026-11-29, not \"{date}\"."
                ),
            );
        }
    }
    // A wrong length is still the schema's to refuse.
    assert_eq!(
        reason("ask_period", &call("today", "2026-11-9")),
        "ask_period: today must be at least 10 characters"
    );
}

#[test]
fn a_whole_number_written_as_a_decimal_is_that_number() {
    let slot = |step: &str, first: &str| {
        format!(
            r#"{{"label": "Start", "first_hour": {first}, "last_hour": 17, "step_minutes": {step}, "length_minutes": 45, "booked_minutes": []}}"#
        )
    };
    for step in ["15", "15.0", "3e1", "60.0"] {
        assert_eq!(
            validate("ask_time_slot", &v(&slot(step, "9.0"))),
            Ok(()),
            "{step}"
        );
    }
    assert_eq!(
        reason("ask_time_slot", &slot("15.5", "9")),
        "ask_time_slot: step_minutes must be one of 15, 30, 60"
    );
    assert_eq!(
        reason("ask_time_slot", &slot("20", "9")),
        "ask_time_slot: step_minutes must be one of 15, 30, 60"
    );
}
