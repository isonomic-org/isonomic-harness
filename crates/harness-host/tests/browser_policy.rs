// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser kit's policy through the host: a session approval covers
//! one site, a foreign frame is its own site, answering a dialog asks
//! with its text, a page of a site the person signed in to reads private
//! data, and a helper session never acts on pages.

mod web_rig;

use harness_core::access::Scope;
use harness_core::*;
use harness_host::user_actions::Target;
use harness_toolkit::browser::Doc;
use harness_tools::Kit;
use web_rig::*;

const SHOP: &str = "https://shop.example/";
const PAY: &str = "https://pay.example/checkout";
const MAIL: &str = "https://mail.example/";

fn site(id: &str) -> Option<Scope> {
    Some(Scope {
        kind: ScopeKind::Site,
        id: id.into(),
        label: id.into(),
    })
}

/// A rig whose shop links to another site, holds a frame of that site,
/// and a button that asks before deleting; and a mail page.
fn shop() -> Rig {
    let r = rig(false);
    let page = Doc::new("Shop")
        .heading("Shop")
        .link("Checkout", PAY)
        .button("Add to basket", None)
        .button("Delete", None)
        .confirms("Delete this item?")
        .frame("Payment", Some("pay.example"))
        .button("Pay with card", None)
        .end_frame();
    r.surface.serve(SHOP, page);
    let checkout = Doc::new("Checkout").heading("Pay").button("Pay now", None);
    r.surface.serve(PAY, checkout);
    let mail = Doc::new("Mail")
        .heading("Inbox")
        .text("Quarterly numbers attached.");
    r.surface.serve(MAIL, mail.button("Archive", None));
    r
}

fn open(r: &Rig, s: &SessionId, url: &str) -> ToolResult {
    let input = format!("{{\"url\":\"{url}\"}}");
    r.turn(s, "Open it.", &[("page_open", &input)]);
    r.results(s).pop().expect("a result")
}

fn act(r: &Rig, s: &SessionId, args: &str) {
    r.turn(s, "Do it.", &[("page_act", args)]);
}

fn click(name_ref: &str) -> String {
    format!("{{\"page\":\"p1\",\"ref\":\"{name_ref}\",\"action\":\"click\"}}")
}

/// The person allows page_act on the shop for the session, by a click.
fn allow_shop(r: &Rig, s: &SessionId, opened: &ToolResult) {
    act(r, s, &click(&ref_in(opened, "Add to basket")));
    assert_eq!(r.asked(s).last().unwrap().scope, site("shop.example"));
    r.allow(s, Some(Remember::Session));
    let before = r.asked(s).len();
    act(r, s, &click(&ref_in(opened, "Add to basket")));
    assert_eq!(r.asked(s).len(), before, "the session approval covers it");
}

// T-WEB-17-4
#[test]
fn session_approval_covers_one_site_only() {
    let r = shop();
    let s = r.create("supervised");
    let opened = open(&r, &s, SHOP);
    allow_shop(&r, &s, &opened);
    act(&r, &s, &click(&ref_in(&opened, "Checkout")));
    let moved = r.results(&s).pop().unwrap();
    assert!(text(&moved).contains(PAY), "{}", text(&moved));
    let before = r.asked(&s).len();
    act(&r, &s, &click(&ref_in(&moved, "Pay now")));
    let asked = r.asked(&s);
    assert_eq!(asked.len(), before + 1);
    assert_eq!(asked.last().unwrap().scope, site("pay.example"));
}

// T-WEB-20-3
#[test]
fn accept_asks_with_the_dialog_text() {
    let r = shop();
    let s = r.create("supervised");
    let opened = open(&r, &s, SHOP);
    act(&r, &s, &click(&ref_in(&opened, "Delete")));
    r.allow(&s, Some(Remember::Once));
    let held = r.results(&s).pop().unwrap();
    assert!(text(&held).contains("Delete this item?"), "{}", text(&held));
    let before = r.asked(&s).len();
    act(&r, &s, "{\"page\":\"p1\",\"action\":\"accept\"}");
    let asked = r.asked(&s);
    assert_eq!(asked.len(), before + 1);
    let rows: Vec<(&str, &str)> = asked
        .last()
        .unwrap()
        .preview
        .iter()
        .map(|p| (p.label.as_str(), p.value.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Site", "shop.example"),
            ("Dialog", "confirm: Delete this item?"),
            ("Answer", "Accept"),
        ]
    );
}

// T-WEB-21-2
#[test]
fn outer_site_approval_does_not_cover_a_foreign_frame() {
    let r = shop();
    let s = r.create("supervised");
    let opened = open(&r, &s, SHOP);
    allow_shop(&r, &s, &opened);
    let before = r.asked(&s).len();
    act(&r, &s, &click(&ref_in(&opened, "Pay with card")));
    let asked = r.asked(&s);
    assert_eq!(asked.len(), before + 1);
    let ask = asked.last().unwrap();
    assert_eq!(ask.scope, site("pay.example"));
    assert_eq!(ask.preview[0].value, "pay.example (inside shop.example)");
}

/// The person takes over p1 and hands it back signed in.
fn sign_in(r: &Rig, s: &SessionId) {
    let target = Target::BrowserTakeOver { page: "p1".into() };
    let token = r.m.action_token(&r.shell, s, target);
    let host = &r.m.host;
    r.m.block_on(host.browser_take_over(&r.shell, s, "p1", &token))
        .unwrap();
    r.m.block_on(host.browser_hand_back(&r.shell, s, Some(true)))
        .unwrap();
}

/// The rule the next outward call asks under: a page action on the mail
/// site, which the session allowed.
fn next_rule(r: &Rig, s: &SessionId, opened: &ToolResult) -> Option<ApprovalRequest> {
    let before = r.asked(s).len();
    act(r, s, &click(&ref_in(opened, "Archive")));
    r.asked(s).get(before).cloned()
}

/// A session with p1 open on the mail site, page_act there allowed for
/// the session, and the person signed in to it.
fn signed_in_mail(r: &Rig, s: &SessionId) -> ToolResult {
    let opened = open(r, s, MAIL);
    act(r, s, &click(&ref_in(&opened, "Archive")));
    assert_eq!(r.asked(s).last().unwrap().scope, site("mail.example"));
    r.allow(s, Some(Remember::Session));
    assert!(
        next_rule(r, s, &opened).is_none(),
        "allowed for the session"
    );
    sign_in(r, s);
    let pages = r.m.block_on(r.m.host.browser_pages(&r.shell, s)).unwrap();
    assert!(pages[0].signed_in);
    opened
}

// T-WEB-23-2
#[test]
fn reading_a_signed_in_page_sets_both_flags() {
    let r = shop();
    let s = r.create("supervised");
    let opened = signed_in_mail(&r, &s);
    // Signing in alone sets no flag: the allowed action still runs.
    assert!(next_rule(&r, &s, &opened).is_none());
    r.turn(&s, "Read it.", &[("page_read", "{\"page\":\"p1\"}")]);
    let read = r.results(&s).pop().unwrap();
    assert_eq!(read.outcome, ToolOutcome::Ok);
    // Private data and outside content are both in: the next outward
    // action asks under the three-flag rule.
    let ask = next_rule(&r, &s, &opened).expect("an ask");
    assert_eq!(ask.rule, ApprovalRule::ThreeFlag);
}

// T-WEB-23-3
#[test]
fn session_approval_stops_covering_actions_once_both_flags_are_set() {
    let r = shop();
    let s = r.create("supervised");
    let opened = signed_in_mail(&r, &s);
    r.turn(&s, "Read it.", &[("page_read", "{\"page\":\"p1\"}")]);
    let ask = next_rule(&r, &s, &opened).expect("an ask");
    assert_eq!(ask.rule, ApprovalRule::ThreeFlag);
    assert_eq!(ask.remember, Some(Remember::Once), "only once is offered");
    // The window's notice for a three-flag ask names private data and
    // web content; the ask is for this site's action.
    assert_eq!(ask.scope, site("mail.example"));
    assert_eq!(ask.preview[0].value, "mail.example");
}

// T-WEB-38-1
#[test]
fn helper_sessions_are_never_offered_page_act() {
    let surface = std::sync::Arc::new(harness_toolkit::browser::ScriptedSurface::new());
    let kit = harness_toolkit::BrowserKit::new(surface);
    let names = |class: SessionClass| -> Vec<String> {
        let (app, one) = (AppId::from("chat"), SessionId::from("s1"));
        let tools = Kit::tools(&kit, &app, &one, &class);
        tools.iter().map(|t| t.spec().name).collect()
    };
    assert_eq!(
        names(SessionClass::Delegated),
        ["page_open", "page_read", "page_close"]
    );
    assert!(names(SessionClass::Interactive).contains(&"page_act".to_owned()));
}
