// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which computer tools a session is offered: the two switches, the
//! session's class and app, the helper's permissions and the budget.

mod computer_bench;

use computer_bench::*;
use harness_core::*;
use harness_host::*;
use harness_senses::screen::{ComputerSettings, DeskStatus, Permit};
use harness_toolkit::grants::switches::{AppKindHint, NOT_OWN};

const ALL: [&str; 9] = [
    "screen_read",
    "screen_act",
    "screen_apps",
    "screen_wait",
    "screen_look",
    "screen_steps",
    "screen_point",
    "clipboard_write",
    "clipboard_read",
];

fn names(of: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = of.iter().map(|s| (*s).to_owned()).collect();
    v.sort();
    v
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn first_turn(b: &Bench, preset: &str) -> SessionId {
    let s = b.create(preset);
    b.m.model.text("Hello.");
    b.say(&s);
    s
}

// T-CMP-02-2
#[test]
fn acting_tools_need_the_control_switch() {
    let b = bench();
    let s = first_turn(&b, "pc");
    let both = sorted(b.computer(&s));
    assert_eq!(both, names(&ALL[..8]), "both switches");
    b.switch(Switch::Control, false);
    let s = first_turn(&b, "pc");
    let read = [
        "screen_read",
        "screen_apps",
        "screen_wait",
        "screen_look",
        "screen_point",
    ];
    assert_eq!(sorted(b.computer(&s)), names(&read), "screen only");
    b.switch(Switch::Screen, false);
    let s = first_turn(&b, "pc");
    assert!(b.computer(&s).is_empty(), "neither");
    // With a budget of 4 and both switches the core tools come first.
    let intel = bench_with(scene(), Default::default(), Some(Profile::Intel));
    let s = first_turn(&intel, "pc");
    // That profile's 2 KiB of specs leaves the fourth out.
    let want = ["screen_act", "screen_apps", "screen_read"];
    assert_eq!(sorted(intel.computer(&s)), names(&want));
}

// T-CMP-02-3
#[test]
fn view_sessions_are_offered_no_computer_tool() {
    let b = bench();
    let view = AppId::from("view");
    let refused =
        b.m.grants
            .set_switch(&view, &Switch::Screen, true, AppKindHint::Other);
    assert_eq!(refused.unwrap_err(), NOT_OWN);
    // A View's own session holds neither switch, so nothing of the kit.
    let v = b.m.caller(&b.m.app_token("view", AppKind::View));
    let put =
        b.m.host
            .put_preset(&v, preset("pc", "interactive", "trusted"));
    if b.m.block_on(put).is_ok() {
        let made =
            b.m.host
                .create_session(&v, &PresetId::from("pc"), CreateOptions::default());
        if let Ok(s) = b.m.block_on(made) {
            b.m.model.text("Hello.");
            let input = Input {
                content: vec![Block::text("Hi.")],
                client_ref: None,
                user_action: None,
                screen: false,
            };
            let _ = b.m.block_on(b.m.host.send(&v, &s, input));
            assert!(b.computer(&s).is_empty());
        }
    }
}

// T-CMP-02-4
#[test]
fn no_desktop_means_no_tools() {
    let b = bench_with(scene().absent(), Default::default(), None);
    let s = first_turn(&b, "pc");
    assert!(b.computer(&s).is_empty());
    assert!(b.offered(&s).iter().any(|n| n == "now"));
}

// T-CMP-03-3
#[test]
fn a_revoked_permission_removes_acting_tools() {
    let b = bench();
    let s = first_turn(&b, "pc");
    assert!(b.computer(&s).iter().any(|n| n == "screen_act"));
    b.desk.set_permits(DeskStatus {
        accessibility: Permit::Denied,
        screen_recording: Permit::Granted,
        post_events: Permit::Granted,
    });
    b.kit.changed();
    b.m.model.text("Again.");
    b.say(&s);
    let now = b.computer(&s);
    assert!(!now.is_empty(), "reading by pictures stays");
    let acting = ["screen_act", "screen_steps", "clipboard_write"];
    assert!(now.iter().all(|n| !acting.contains(&n.as_str())), "{now:?}");
}

// T-CMP-24-3
#[test]
fn clipboard_read_is_offered_only_when_switched_on() {
    let b = bench();
    let s = first_turn(&b, "pc");
    assert!(!b.computer(&s).iter().any(|n| n == "clipboard_read"));
    let on = ComputerSettings {
        clipboard_read: true,
        ..Default::default()
    };
    let b = bench_with(scene(), on, None);
    let s = first_turn(&b, "pc");
    assert_eq!(sorted(b.computer(&s)), names(&ALL));
}
