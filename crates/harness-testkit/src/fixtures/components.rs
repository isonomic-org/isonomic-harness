// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! components: Chat on a standard machine, created by an app that offers
//! three show components, two ask components and its catalog
//! (`docs/components.md`).
//!
//! | Turn | What it records |
//! | --- | --- |
//! | - | `components` on `session.start`; the catalog as the last section of `system(preset)`; only the offered components among the tools |
//! | 1 | four display calls in one batch: three shown, the fourth over the turn's limit, `display.limit`, shown as its text |
//! | 2 | two asks answered, a third over the turn's limit, `ask.limit` and "Ask in words instead.", and the model asks in words |
//!
//! Results read as the loop writes them.

use super::asks_script::*;
use super::build::*;
use crate::recorder::Recorder;
use crate::tools;
use harness_core::ask::{ask_spec, ask_tool_spec};
use harness_core::components::{self, Components};
use harness_core::display::display_tool_spec;
use harness_core::*;

const PROMPT: &str = "You are Isonomic, an assistant that runs on the person's own device.";

/// The app's catalog, as it reaches the system text.
pub const CATALOG: &str = "Components you can use:\n\
- show_table: comparing 3 or more items on shared columns. Not for one item.\n\
- show_metrics: 2 to 6 headline numbers. Not for a single figure.\n\
- show_chart: a trend or a share that needs a picture. Not for 2 values.\n\
- ask_form: 2 to 6 typed fields you need to continue.\n\
- ask_period: a range of dates.\n\
Answer in words unless a component makes the answer easier to use.";

const SHOWS: [&str; 3] = ["show_table", "show_metrics", "show_chart"];
const ASKS: [&str; 2] = ["ask_form", "ask_period"];

const TABLE: &str = r#"{"columns": [{"title": "Model"}, {"title": "Price", "numeric": true}, {"title": "Battery (h)", "numeric": true}], "rows": [["Aria 14", "1,199", "14"], ["Kite 13", "999", "11"], ["Orbit 16", "1,449", "9"]], "fallback_text": "Kite 13 999 (11 h), Aria 14 1,199 (14 h), Orbit 16 1,449 (9 h)."}"#;
const METRICS: &str = r#"{"metrics": [{"label": "Cheapest", "value": "999"}, {"label": "Longest battery", "value": "14 h"}], "fallback_text": "Cheapest 999; longest battery 14 h."}"#;
const CHART: &str = r#"{"kind": "line", "unit": "price", "points": [{"label": "Sep", "value": 1299}, {"label": "Oct", "value": 1249}, {"label": "Nov", "value": 1199}], "fallback_text": "Aria 14: 1,299 in September, 1,249 in October, 1,199 in November."}"#;
const WEIGHTS: &str = r#"{"columns": [{"title": "Model"}, {"title": "Weight (kg)", "numeric": true}], "rows": [["Aria 14", "1.3"], ["Kite 13", "1.1"], ["Orbit 16", "1.9"]], "fallback_text": "Kite 13 1.1 kg, Aria 14 1.3 kg, Orbit 16 1.9 kg."}"#;
const ADDRESS: &str = r#"{"title": "Delivery", "fields": [{"name": "street", "label": "Street", "kind": "text", "required": true}, {"name": "city", "label": "City", "kind": "text", "required": true}]}"#;
const WHEN: &str = r#"{"label": "When can someone take the delivery?", "today": "2026-12-13", "earliest": "2026-12-15"}"#;
const PHONE: &str = r#"{"title": "Courier", "fields": [{"name": "phone", "label": "Phone for the courier", "kind": "text"}]}"#;

/// The tools the session offers: `ask_user`, the asks and shows both the
/// preset and the app have, in the preset's order.
fn offered() -> Vec<ToolSpec> {
    let mut all = vec![tools::ask_user()];
    let ask = |n: &&str| ask_tool_spec(ask_spec(n).expect("an ask spec"));
    all.extend(ASKS.iter().map(ask));
    all.extend(SHOWS.iter().map(|n| display_tool_spec(n).expect("a show")));
    all
}

fn shown(r: &mut Recorder, s: &mut crate::recorder::Ctx, id: &str) {
    let mut res = result(id, ToolOutcome::Ok, text("shown"));
    res.display = Some(DisplayOutcome::Shown);
    r.display_result(s, res);
}

pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let offer = Components {
        show: SHOWS.iter().map(|n| n.to_string()).collect(),
        ask: ASKS.iter().map(|n| n.to_string()).collect(),
        catalog: Some(CATALOG.into()),
        batch: false,
    };
    let mut start = interactive_start("chat", "chat", Profile::Standard);
    start.components = Some(offer);
    let mut s = r.session(start, "local:small");
    r.preset_prompt(&mut s, &format!("{PROMPT}\n\n{CATALOG}"));

    // Turn 1: four display calls in one batch; a turn draws three.
    begin(&mut r, &mut s, "Compare these three laptops for me.", 0);
    lead(
        &mut r,
        &mut s,
        "Here they are side by side.",
        Some(offered()),
    );
    let spec = |n: &str| display_tool_spec(n).expect("a show");
    let calls = [
        ("show_table", TABLE),
        ("show_metrics", METRICS),
        ("show_chart", CHART),
        ("show_table", WEIGHTS),
    ];
    let ids: Vec<String> = calls
        .iter()
        .map(|(name, input)| {
            let id = r.id("cal");
            let input = serde_json::from_str(input).expect("fixture JSON");
            r.call(&mut s, call(&id, &spec(name), input, Some(0)));
            id
        })
        .collect();
    for id in &ids[..3] {
        shown(&mut r, &mut s, id);
    }
    let said = components::SHOWN_AS_TEXT_LIMIT;
    let mut over = result(&ids[3], ToolOutcome::Error, text(said));
    over.error = Some(ErrorInfo::new(components::DISPLAY_LIMIT, said));
    over.display = Some(DisplayOutcome::Fallback);
    r.display_result(&mut s, over);
    close(
        &mut r,
        &mut s,
        "The Kite 13 is the cheapest and the lightest; the Aria 14 lasts longest.",
    );

    // Turn 2: two asks reach the person; a third is refused.
    begin(&mut r, &mut s, "Order the Kite 13 for me.", 30_000);
    lead(&mut r, &mut s, "Where should it go?", None);
    let form = ask(&mut r, &mut s, "ask_form", ADDRESS);
    let values = r#"{"street":"Rua das Flores 12","city":"Lisbon"}"#;
    answered(&mut r, &mut s, &form, values, 21_000);
    lead(&mut r, &mut s, "", None);
    let when = ask(&mut r, &mut s, "ask_period", WHEN);
    let values = r#"{"start":"2026-12-16","end":"2026-12-17"}"#;
    answered(&mut r, &mut s, &when, values, 8_000);
    lead(&mut r, &mut s, "", None);
    let phone = ask(&mut r, &mut s, "ask_form", PHONE);
    let said = components::ASK_IN_WORDS;
    let mut res = result(&phone, ToolOutcome::Error, text(said));
    res.error = Some(ErrorInfo::new(components::ASK_LIMIT, said));
    r.display_result(&mut s, res);
    close(
        &mut r,
        &mut s,
        "Last thing: which phone number should the courier call?",
    );
    r.finish()
}
