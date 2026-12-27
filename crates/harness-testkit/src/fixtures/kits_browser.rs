// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! kits-browser: the browser kit under the web grant. A page is opened
//! and read without asking. An action asks, with the site, the element
//! and the text; it is allowed for the session on that site, and the next
//! actions there run. A link leads to another site, where an action asks
//! again and is denied. The page is closed.
//!
//! The pages are the ones harness-toolkit's surface contract serves; its
//! tests replay every recorded call over them to check the results.

use super::build::*;
use super::kits_web::*;
use crate::recorder::Recorder;
use harness_core::kits::BROWSER_SPECS;
use harness_core::*;

const SHOP: &str = "https://shop.example.org/";
const PAY: &str = "https://pay.example.net/checkout";

/// The meta of a page view: part 1 of 1 of the page.
fn meta(scope: &str, address: &str) -> Value {
    Value::object([
        ("scope", Value::from(scope)),
        ("backend", Value::from("host")),
        ("page", Value::from("p1")),
        ("address", Value::from(address)),
        ("show", Value::from("page")),
        ("part", Value::from(1u64)),
        ("parts", Value::from(1u64)),
    ])
}

/// The meta of an action's result.
fn acted(scope: &str, address: &str, action: &str, navigated: bool) -> Value {
    Value::object([
        ("scope", Value::from(scope)),
        ("backend", Value::from("host")),
        ("page", Value::from("p1")),
        ("address", Value::from(address)),
        ("action", Value::from(action)),
        ("navigated", Value::from(navigated)),
    ])
}

/// The shop's page as text, its first ref being `first`.
fn shop(first: u32) -> String {
    let e = |n: u32| first + n;
    format!(
        "Page p1: Shop\n{SHOP}\n- heading \"Shop\" [level=1]\n- text: Tea and teapots.\n\
         - link \"Checkout\" [ref=e{}]\n- textbox \"Search\" = \"\" [ref=e{}]\n\
         - textbox \"Password\" [secret] [ref=e{}]\n- combobox \"Sort by\" options: Price | Name [ref=e{}]\n\
         - button \"Go\" [ref=e{}]\nOpen pages: p1 Shop (example.org).\n",
        e(0),
        e(1),
        e(2),
        e(3),
        e(4)
    )
}

fn act<const N: usize>(pairs: [(&str, &str); N]) -> Value {
    let mut all = vec![("page", Value::from("p1"))];
    all.extend(pairs.map(|(k, v)| (k, Value::from(v))));
    Value::object(all)
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    let offered: Vec<ToolSpec> = BROWSER_SPECS.iter().map(|k| k.tool_spec()).collect();
    let site = |id: &str| scope(ScopeKind::Site, id);

    // Turn 1: opening and reading run.
    open(
        &mut r,
        &mut s,
        "Open the tea shop and find its search box.",
        Some(offered),
        false,
    );
    ran(
        &mut r,
        &mut s,
        "cal_0001",
        "page_open",
        object([("url", SHOP)]),
        &shop(1),
        meta("pages", SHOP),
    );
    again(&mut r, &mut s);
    ran(
        &mut r,
        &mut s,
        "cal_0002",
        "page_read",
        act([("find", "search")]),
        "Page p1: Shop\nhttps://shop.example.org/\n- textbox \"Search\" = \"\" [ref=e2]\nOpen pages: p1 Shop (example.org).\n",
        meta("pages", SHOP),
    );
    close(&mut r, &mut s, "The shop is open; its search box is e2.");

    // Turn 2: an action asks and is allowed for the session on the site;
    // the next action there runs.
    open(&mut r, &mut s, "Search it for green tea.", None, false);
    let typing = act([("ref", "e2"), ("action", "type"), ("text", "green tea")]);
    asked(
        &mut r,
        &mut s,
        Ask {
            id: "cal_0003",
            tool: "page_act",
            input: typing,
            rule: ApprovalRule::ActsOutward,
            scope: site("example.org"),
            preview: items([
                ("Site", "example.org"),
                ("Action", "type"),
                ("On", "textbox \"Search\""),
                ("Text", "green tea"),
            ]),
            remember: Remember::Session,
        },
        Decision::Allow,
        Some(Remember::Session),
    );
    // The result is what changed: the field's new line under the heading.
    let typed = format!(
        "The page changed.\nPage p1: Shop\n{SHOP}\n- heading \"Shop\" [level=1]\n\
         + - textbox \"Search\" = \"green tea\" [ref=e2]\nOpen pages: p1 Shop (example.org).\n"
    );
    finished(
        &mut r,
        &mut s,
        "cal_0003",
        &typed,
        acted("example.org", SHOP, "type", false),
    );
    again(&mut r, &mut s);
    ran(
        &mut r,
        &mut s,
        "cal_0004",
        "page_act",
        act([("ref", "e2"), ("action", "submit")]),
        "Went to https://shop.example.org/results.\nPage p1: Results\nhttps://shop.example.org/results\n- heading \"Results\" [level=1]\n- text: Green tea, 4.50\n- link \"Home\" [ref=e6]\nOpen pages: p1 Results (example.org).\n",
        acted("example.org", "https://shop.example.org/results", "submit", true),
    );
    close(&mut r, &mut s, "Green tea is 4.50.");

    // Turn 3: back and a link run on the allowed site; the link leads to
    // another site, where an action asks again.
    open(&mut r, &mut s, "Go back, check out and pay.", None, false);
    let back = format!("Went to {SHOP}.\n{}", shop(7));
    ran(
        &mut r,
        &mut s,
        "cal_0005",
        "page_act",
        act([("action", "back")]),
        &back,
        acted("example.org", SHOP, "back", true),
    );
    again(&mut r, &mut s);
    ran(
        &mut r,
        &mut s,
        "cal_0006",
        "page_act",
        act([("ref", "e7"), ("action", "click")]),
        "Went to https://pay.example.net/checkout.\nPage p1: Checkout\nhttps://pay.example.net/checkout\n- heading \"Pay\" [level=1]\n- button \"Pay now\" [ref=e12]\nOpen pages: p1 Checkout (example.net).\n",
        acted("example.org", PAY, "click", true),
    );
    again(&mut r, &mut s);
    asked(
        &mut r,
        &mut s,
        Ask {
            id: "cal_0007",
            tool: "page_act",
            input: act([("ref", "e12"), ("action", "click")]),
            rule: ApprovalRule::ActsOutward,
            scope: site("example.net"),
            preview: items([
                ("Site", "example.net"),
                ("Action", "click"),
                ("On", "button \"Pay now\""),
            ]),
            remember: Remember::Session,
        },
        Decision::Deny,
        None,
    );
    again(&mut r, &mut s);
    ran(
        &mut r,
        &mut s,
        "cal_0008",
        "page_close",
        act([]),
        "Closed p1.\nOpen pages: none.\n",
        Value::object([
            ("scope", Value::from("pages")),
            ("backend", Value::from("host")),
            ("page", Value::from("p1")),
        ]),
    );
    close(
        &mut r,
        &mut s,
        "I stopped at the payment page, since you did not allow it, and closed the page.",
    );
    r.finish()
}
