// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! browser-control: the person takes over a page to sign in and hands it
//! back. The log records both as `browser.person_control`; neither, nor
//! any activity line, enters a model request. Reading the signed-in page
//! reads private data, so the next action asks under the three-flag rule
//! and is allowed once.

use super::build::*;
use super::kits_web::*;
use crate::recorder::Recorder;
use harness_core::kits::BROWSER_SPECS;
use harness_core::*;

const SHOP: &str = "https://shop.example/";

fn meta() -> Value {
    Value::object([
        ("scope", Value::from("pages")),
        ("backend", Value::from("host")),
        ("page", Value::from("p1")),
        ("address", Value::from(SHOP)),
        ("show", Value::from("page")),
        ("part", Value::from(1u64)),
        ("parts", Value::from(1u64)),
    ])
}

fn control(page: &str, on: bool, site: Option<&str>, signed_in: Option<bool>) -> Event {
    Event::BrowserControl(BrowserControl {
        page: page.into(),
        on,
        site: site.map(str::to_owned),
        signed_in,
    })
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, "You are a helpful assistant.");
    let offered: Vec<ToolSpec> = BROWSER_SPECS.iter().map(|k| k.tool_spec()).collect();

    // Turn 1: the page asks for a sign in, which is the person's to do.
    open(
        &mut r,
        &mut s,
        "Open my shop account.",
        Some(offered),
        false,
    );
    let form = format!(
        "Page p1: Sign in\n{SHOP}\n- heading \"Sign in\" [level=1]\n\
         - textbox \"Email\" = \"\" [ref=e1]\n- textbox \"Password\" [secret] [ref=e2]\n\
         - button \"Sign in\" [ref=e3]\nOpen pages: p1 Sign in (shop.example).\n"
    );
    let input = object([("url", SHOP)]);
    ran(
        &mut r,
        &mut s,
        "cal_0001",
        "page_open",
        input,
        &form,
        meta(),
    );
    close(
        &mut r,
        &mut s,
        "The shop asks you to sign in. Please take over p1 and sign in.",
    );

    // The person takes over and hands back, signed in.
    let mut idle = s.clone();
    (idle.turn, idle.step) = (None, None);
    r.emit(&idle, control("p1", true, None, None));
    r.advance(30_000);
    r.emit(
        &idle,
        control("p1", false, Some("shop.example"), Some(true)),
    );
    r.advance(5_000);

    // Turn 2: the signed-in page is read; the next action asks under the
    // three-flag rule and is allowed once.
    open(&mut r, &mut s, "Done. Show my last order.", None, false);
    let account = format!(
        "Page p1: Account\n{SHOP}\n- heading \"Account\" [level=1]\n\
         - text: Last order: two tins of green tea.\n- button \"Reorder\" [ref=e3]\n\
         Open pages: p1 Account (shop.example, signed in).\n"
    );
    let read = object([("page", "p1")]);
    ran(
        &mut r,
        &mut s,
        "cal_0002",
        "page_read",
        read,
        &account,
        meta(),
    );
    again(&mut r, &mut s);
    let click = object([("page", "p1"), ("ref", "e3"), ("action", "click")]);
    let ask = Ask {
        id: "cal_0003",
        tool: "page_act",
        input: click,
        rule: ApprovalRule::ThreeFlag,
        scope: scope(ScopeKind::Site, "shop.example"),
        preview: items([
            ("Site", "shop.example"),
            ("Action", "click"),
            ("On", "button \"Reorder\""),
        ]),
        remember: Remember::Once,
    };
    asked(&mut r, &mut s, ask, Decision::Allow, None);
    // The judged effects: a page of a signed-in site also reads private
    // data.
    let card = r.events.iter_mut().rev().find_map(|e| match &mut e.event {
        Event::ApprovalRequest(a) => Some(a),
        _ => None,
    });
    card.expect("the ask")
        .effects
        .push(Effect::ReadsPrivateData);
    let done = format!(
        "The page changed.\nPage p1: Account\n{SHOP}\n- heading \"Account\" [level=1]\n\
         + - text: Reordered.\nOpen pages: p1 Account (shop.example, signed in).\n"
    );
    let acted = Value::object([
        ("scope", Value::from("shop.example")),
        ("backend", Value::from("host")),
        ("page", Value::from("p1")),
        ("address", Value::from(SHOP)),
        ("action", Value::from("click")),
        ("navigated", Value::from(false)),
    ]);
    finished(&mut r, &mut s, "cal_0003", &done, acted);
    close(
        &mut r,
        &mut s,
        "Your last order was two tins of green tea; I reordered it.",
    );
    r.finish()
}
