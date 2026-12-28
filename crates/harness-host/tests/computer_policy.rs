// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The computer tools under the host's policy: reading runs unasked and
//! marks the session, every action asks with its card, refusals reach no
//! card, and plan mode sends nothing to an app.

mod computer_bench;

use computer_bench::*;
use harness_core::*;
use harness_host::*;
use harness_senses::screen::fake::Win;

fn rules(b: &Bench, s: &SessionId) -> Vec<ApprovalRule> {
    b.asked(s).into_iter().map(|r| r.rule).collect()
}

fn item<'a>(r: &'a ApprovalRequest, label: &str) -> Option<&'a str> {
    let found = r.preview.iter().find(|i| i.label == label);
    found.map(|i| i.value.as_str())
}

const FOCUS_MAIL: &str = r#"{"action":"focus","text":"Mail"}"#;

// T-CMP-04-4
#[test]
fn screen_read_runs_unasked_and_sets_both_flags() {
    let b = bench();
    // Before any read an action asks for running code.
    let fresh = b.create("pc");
    b.call(&fresh, "screen_act", FOCUS_MAIL);
    assert_eq!(rules(&b, &fresh), [ApprovalRule::ExecutesCode]);
    let s = b.create("pc");
    b.call(&s, "screen_read", "{}");
    assert!(b.asked(&s).is_empty(), "reading asks nothing");
    assert!(b.last(&s).contains("App: Notes."), "{}", b.last(&s));
    // Private and outside: the next action asks under three flags.
    b.call(&s, "screen_act", FOCUS_MAIL);
    assert_eq!(rules(&b, &s), [ApprovalRule::ThreeFlag]);
}

// T-CMP-09-3
#[test]
fn refusals_never_reach_an_approval() {
    let prompt = app("org.example.prompt", "Prompt");
    let desk = scene()
        .window(Win::new(prompt, "Allow?", &["button \"OK\""]))
        .protected("org.example.prompt")
        .excluded(MAIL);
    let b = bench_with(desk, Default::default(), None);
    let s = b.create("pc");
    b.call(&s, "screen_read", r#"{"app":"Prompt"}"#);
    b.call(&s, "screen_act", r#"{"action":"click","ref":"e1"}"#);
    let code = b.last_code(&s);
    assert_eq!(code.as_deref(), Some("computer.protected_app"));
    b.call(&s, "screen_act", FOCUS_MAIL);
    let code = b.last_code(&s);
    assert_eq!(code.as_deref(), Some("computer.excluded_app"));
    b.call(&s, "screen_act", r#"{"action":"click","ref":"e9"}"#);
    assert_eq!(b.last_code(&s).as_deref(), Some("computer.stale_ref"));
    assert!(b.asked(&s).is_empty(), "{:?}", b.asked(&s));
    assert!(b.desk.sent().is_empty());
}

// T-CMP-16-3
#[test]
fn screen_act_asks_at_every_autonomy_level() {
    let b = bench();
    for (preset, rule) in [
        ("pc-strict", ApprovalRule::Autonomy),
        ("pc", ApprovalRule::ExecutesCode),
        ("pc-trusted", ApprovalRule::ExecutesCode),
    ] {
        let s = b.create(preset);
        b.call(&s, "screen_act", FOCUS_MAIL);
        let asked = b.asked(&s);
        assert_eq!(asked.len(), 1, "{preset}");
        assert_eq!(asked[0].rule, rule, "{preset}");
        assert_eq!(asked[0].remember, Some(Remember::Once), "{preset}");
        assert_eq!(asked[0].reversible, Some(false), "{preset}");
        assert!(b.desk.sent().is_empty(), "nothing before the answer");
    }
}

// T-CMP-17-4
#[test]
fn front_warning_only_for_event_route() {
    let desk = scene().no_action("button \"New\"");
    let b = bench_with(desk, Default::default(), None);
    let s = b.create("pc");
    b.call(&s, "screen_read", "{}");
    b.call(&s, "screen_act", r#"{"action":"click","ref":"e1"}"#);
    let card = b.asked(&s).pop().unwrap();
    assert_eq!(item(&card, "Route"), Some("may bring the app to the front"));
    let warned = "This may bring Notes to the front.";
    assert_eq!(item(&card, "Warning"), Some(warned));
    b.decide(&s, DecisionInput::Deny);
    b.call(
        &s,
        "screen_act",
        r#"{"action":"type","ref":"e2","text":"Eggs"}"#,
    );
    let card = b.asked(&s).pop().unwrap();
    assert_eq!(item(&card, "Route"), Some("by element"));
    assert_eq!(item(&card, "Warning"), None);
}

// T-CMP-23-4
#[test]
fn open_asks_with_app_scope() {
    let desk = scene().installed(app("org.example.calendar", "Calendar"));
    let b = bench_with(desk, Default::default(), None);
    let s = b.create("pc-trusted");
    b.call(&s, "screen_act", r#"{"action":"open","text":"Calendar"}"#);
    let card = b.asked(&s).pop().expect("open asks");
    let scope = card.scope.clone().unwrap();
    assert_eq!(scope.kind, ScopeKind::App);
    assert_eq!(scope.id, "org.example.calendar");
    assert_eq!(item(&card, "Action"), Some("Open Calendar"));
    assert!(b.desk.sent().is_empty());
    b.allow(&s);
    assert_eq!(b.desk.sent().len(), 1);
    assert!(b.desk.running("org.example.calendar"));
}

// T-CMP-27-2
#[test]
fn outward_tool_asks_after_a_screen_read() {
    let b = bench();
    // A tool that sends: run unasked while nothing private or outside
    // was read, asked for under three flags after a screen read.
    let s = b.create("pc-trusted");
    let note = r#"{"text":"Buy milk"}"#;
    b.call(&s, "clipboard_write", note);
    let before = rules(&b, &s);
    b.decide(&s, DecisionInput::Deny);
    b.call(&s, "screen_read", "{}");
    b.call(&s, "screen_act", FOCUS_MAIL);
    let after = rules(&b, &s);
    assert_eq!(before, [ApprovalRule::Grant]);
    assert_eq!(after.last(), Some(&ApprovalRule::ThreeFlag));
}

// T-CMP-29-3
#[test]
fn screen_point_never_asks_and_sets_no_flag() {
    let b = bench();
    let s = b.create("pc-strict");
    b.call(&s, "screen_read", "{}");
    b.allow(&s);
    let asked = b.asked(&s).len();
    b.call(&s, "screen_point", r#"{"ref":"e1","label":"New"}"#);
    assert_eq!(b.asked(&s).len(), asked, "pointing asks nothing");
    assert!(b.last_code(&s).is_none(), "{}", b.last(&s));
    let spec = kits::kit_spec("screen_point").unwrap();
    assert!(spec.effects.is_empty(), "{:?}", spec.effects);
}

// T-CMP-30-2
#[test]
fn one_card_lists_every_step() {
    let b = bench();
    let s = b.create("pc");
    b.call(&s, "screen_read", "{}");
    let steps = r#"{"steps":"click e1\ntype e2 Eggs\nkey enter"}"#;
    b.call(&s, "screen_steps", steps);
    let asked = b.asked(&s);
    assert_eq!(asked.len(), 1);
    let listed = item(&asked[0], "Steps").unwrap();
    assert_eq!(listed.lines().count(), 3, "{listed}");
    b.allow(&s);
    assert_eq!(b.desk.sent().len(), 3, "{}", b.last(&s));
}

#[test]
fn plan_mode_sends_nothing_to_an_app() {
    let b = bench();
    let s = b.create("pc-trusted");
    let clip = b.desk.clipboard_now();
    b.m.block_on(b.m.host.set_mode(&b.a, &s, Mode::Plan))
        .unwrap();
    b.call(&s, "screen_read", "{}");
    assert!(b.last_code(&s).is_none(), "reading stays: {}", b.last(&s));
    b.call(&s, "screen_act", FOCUS_MAIL);
    b.call(&s, "clipboard_write", r#"{"text":"x"}"#);
    assert!(b.asked(&s).is_empty());
    assert!(b.desk.sent().is_empty());
    assert_eq!(b.desk.clipboard_now(), clip);
}
