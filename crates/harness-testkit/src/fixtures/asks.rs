// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! asks: Chat on a standard machine plans a team dinner by asking.
//!
//! | Turn | What it records |
//! | --- | --- |
//! | 1 | `ask_user` four times: a single pick, a multiple pick, text only, skipped |
//! | 2 | `ask_form`, `ask_period` and `ask_time_slot` in one step, and `ask_decisions`, each answered |
//! | 3 | a malformed `ask_form` retried with the reason; the corrected call is skipped |
//! | 4 | an `ask_form` malformed twice: "Ask in words instead.", and the model asks in words |
//! | 5 | an `ask_period` left open when the app disconnects, answered after it comes back |
//! | 6 | an `ask_decisions` whose app stays away: it times out |
//! | 7 | an `ask_form` the person leaves for a new message: `moved_on` |
//! | 8 | that message's turn; an `ask_time_slot` whose answer is unreadable |
//!
//! Results and statuses read as the loop writes them (`docs/ask.md`).

use super::asks_script::*;
use super::build::*;
use crate::recorder::Recorder;
use harness_core::*;

const PROMPT: &str = "You are Isonomic, an assistant that runs on the person's own device.";

const DETAILS: &str = r#"{"title": "Booking details", "description": "For Friday's dinner in Alfama.", "fields": [{"name": "name", "label": "Name on the booking", "kind": "text", "required": true, "placeholder": "Full name"}, {"name": "email", "label": "Email for the confirmation", "kind": "email"}, {"name": "guests", "label": "Guests", "kind": "number", "required": true}, {"name": "seating", "label": "Seating", "kind": "select", "options": ["Inside", "Terrace"]}, {"name": "menu", "label": "Menu", "kind": "choice", "options": ["Set menu", "A la carte"]}, {"name": "cake", "label": "Bring a birthday cake", "kind": "checkbox"}], "submit_label": "Book"}"#;
const DATES: &str = r#"{"label": "Which dates could work?", "today": "2026-11-15", "earliest": "2026-11-16", "latest": "2026-12-18"}"#;
const START: &str = r#"{"label": "When should the table be ready?", "first_hour": 18, "last_hour": 21, "step_minutes": 30, "length_minutes": 120, "booked_minutes": [1140, 1170]}"#;
const EXTRAS: &str = r#"{"decisions": [{"id": "invites", "title": "Send calendar invites to the team?", "detail": "Nine people, Friday evening.", "primary": "Send", "secondary": "Not yet"}, {"id": "deposit", "title": "Pay the deposit now?", "primary": "Pay", "secondary": "Later"}]}"#;
const BAD_TEAM: &str = r#"{"title": "Your dinner details", "fields": [{"name": "diet", "label": "Diet", "kind": "select"}, {"name": "plus_one", "label": "Bringing someone", "kind": "checkbox"}]}"#;
const TEAM: &str = r#"{"title": "Your dinner details", "fields": [{"name": "diet", "label": "Diet", "kind": "select", "options": ["None", "Vegetarian", "Gluten-free"]}, {"name": "plus_one", "label": "Bringing someone", "kind": "checkbox"}]}"#;
const BAD_PAYER: &str = r#"{"fields": [{"name": "payer", "label": "Who pays", "kind": "choice", "options": ["Company card", "Split the bill"]}]}"#;
const NEW_DATES: &str =
    r#"{"label": "Which week instead?", "today": "2026-11-15", "earliest": "2026-11-23"}"#;
const CONFIRM: &str = r#"{"decisions": [{"id": "move", "title": "Move the booking to 27 November?", "primary": "Move", "secondary": "Keep"}]}"#;
const TOAST: &str = r#"{"title": "A toast", "fields": [{"name": "speaker", "label": "Who gives the toast", "kind": "text"}]}"#;
const LATER: &str = r#"{"label": "A later start?", "first_hour": 19, "last_hour": 21, "step_minutes": 30, "length_minutes": 120, "booked_minutes": []}"#;

const TEAM_REASON: &str = "ask_form: fields[0] is a select and needs options.";
const PAYER_REASON: &str = "ask_form: title is required";

pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, PROMPT);

    // Turn 1: ask_user, the engine tool, four ways.
    begin(&mut r, &mut s, "Help me plan the team dinner.", 0);
    lead(&mut r, &mut s, "First, the day.", Some(offered()));
    let q = Asked {
        prompt: "Which evening suits the team?",
        options: &["Thursday", "Friday"],
        multiple: false,
        free_text: false,
    };
    ask_user(&mut r, &mut s, &q, Said::Picked(&["2"]), "Friday");
    lead(&mut r, &mut s, "", None);
    let q = Asked {
        prompt: "Which diets should the menu cover?",
        options: &["Vegetarian", "Vegan", "Gluten-free"],
        multiple: true,
        free_text: false,
    };
    let said = Said::Picked(&["1", "3"]);
    ask_user(&mut r, &mut s, &q, said, "Vegetarian, Gluten-free");
    lead(&mut r, &mut s, "", None);
    let q = Asked {
        prompt: "Which part of town should it be in?",
        options: &[],
        multiple: false,
        free_text: true,
    };
    let place = "Alfama, near the office";
    ask_user(&mut r, &mut s, &q, Said::Text(place), place);
    lead(&mut r, &mut s, "", None);
    let q = Asked {
        prompt: "Is there a budget per person?",
        options: &["Under 30", "30 to 50"],
        multiple: false,
        free_text: true,
    };
    let skipped = "The person skipped this question.";
    ask_user(&mut r, &mut s, &q, Said::Skipped, skipped);
    close(
        &mut r,
        &mut s,
        "Friday in Alfama, with vegetarian and gluten-free dishes. I'll leave the budget open.",
    );

    // Turn 2: each listed ask widget, answered. Asks are serial: the two
    // in one step are answered one after the other.
    begin(&mut r, &mut s, "Good. Book it.", 20_000);
    lead(&mut r, &mut s, "I need a few details.", None);
    let form = ask(&mut r, &mut s, "ask_form", DETAILS);
    let values = r#"{"name":"Ana Lopes","email":"ana@example.com","guests":"9","seating":"Terrace","menu":"Set menu","cake":true}"#;
    answered(&mut r, &mut s, &form, values, 41_000);
    lead(&mut r, &mut s, "", None);
    let dates = ask(&mut r, &mut s, "ask_period", DATES);
    let start = ask(&mut r, &mut s, "ask_time_slot", START);
    let values = r#"{"start":"2026-11-20","end":"2026-11-20"}"#;
    answered(&mut r, &mut s, &dates, values, 9_000);
    answered(&mut r, &mut s, &start, r#"{"start_minutes":1200}"#, 6_000);
    lead(&mut r, &mut s, "Two quick decisions.", None);
    let extras = ask(&mut r, &mut s, "ask_decisions", EXTRAS);
    let values = r#"{"invites":"primary","deposit":"secondary"}"#;
    answered(&mut r, &mut s, &extras, values, 12_000);
    close(
        &mut r,
        &mut s,
        "Booked for Friday 20 November at 8 pm, terrace, set menu for nine. Invites are sent; the deposit can wait.",
    );

    // Turn 3: a malformed form, retried; the person skips the corrected one.
    begin(
        &mut r,
        &mut s,
        "Ask me what the team needs to tell you.",
        15_000,
    );
    lead(&mut r, &mut s, "", None);
    let bad = ask(&mut r, &mut s, "ask_form", BAD_TEAM);
    refused(&mut r, &mut s, &bad, TEAM_REASON);
    lead(&mut r, &mut s, "", None);
    let team = ask(&mut r, &mut s, "ask_form", TEAM);
    unanswered(&mut r, &mut s, &team, "skipped", 5_000);
    close(&mut r, &mut s, "No problem. I'll leave that for later.");

    // Turn 4: malformed twice, so the model asks in words.
    begin(&mut r, &mut s, "And sort out who pays.", 15_000);
    lead(&mut r, &mut s, "", None);
    let bad = ask(&mut r, &mut s, "ask_form", BAD_PAYER);
    refused(&mut r, &mut s, &bad, PAYER_REASON);
    lead(&mut r, &mut s, "", None);
    let bad = ask(&mut r, &mut s, "ask_form", BAD_PAYER);
    refused(&mut r, &mut s, &bad, "Ask in words instead.");
    close(
        &mut r,
        &mut s,
        "Who pays: the company card, or does everyone split the bill?",
    );

    // Turn 5: the window closes while an ask is open, and reopens in time.
    begin(
        &mut r,
        &mut s,
        "The company card. Can we move it a week?",
        25_000,
    );
    lead(&mut r, &mut s, "", None);
    let moved = ask(&mut r, &mut s, "ask_period", NEW_DATES);
    r.advance(8_000);
    gone(&mut r, &s, &moved);
    r.advance(240_000);
    back(&mut r, &s);
    let values = r#"{"start":"2026-11-27","end":"2026-11-27"}"#;
    answered_late(&mut r, &mut s, &moved, values, 14_000, 248_000);
    close(
        &mut r,
        &mut s,
        "Friday 27 November is free at the same time.",
    );

    // Turn 6: the app goes away with an ask open and stays away.
    begin(
        &mut r,
        &mut s,
        "Check with me before you change it.",
        12_000,
    );
    lead(&mut r, &mut s, "", None);
    let confirm = ask(&mut r, &mut s, "ask_decisions", CONFIRM);
    r.advance(3_000);
    gone(&mut r, &s, &confirm);
    timed_out(&mut r, &mut s, &confirm, "ask_decisions");
    close(
        &mut r,
        &mut s,
        "I couldn't reach you to confirm, so the booking stays on 20 November. Tell me if I should move it to the 27th.",
    );
    r.advance(900_000);
    s.turn = None;
    back(&mut r, &s);

    // Turn 7: the person writes instead of answering.
    begin(&mut r, &mut s, "Move it. Anything else to settle?", 10_000);
    lead(&mut r, &mut s, "Moved to the 27th. One more thing.", None);
    let toast = ask(&mut r, &mut s, "ask_form", TOAST);
    unanswered(&mut r, &mut s, &toast, "moved_on", 30_000);
    close(&mut r, &mut s, "We can come back to the toast.");

    // Turn 8: the message that was sent, and an answer the kit cannot read.
    begin(&mut r, &mut s, "Could we start a little later?", 0);
    lead(&mut r, &mut s, "", None);
    let later = ask(&mut r, &mut s, "ask_time_slot", LATER);
    unreadable(&mut r, &mut s, &later, 7_000);
    close(
        &mut r,
        &mut s,
        "What time should the table be ready: 7, 7:30, 8, 8:30 or 9 pm?",
    );
    r.finish()
}
