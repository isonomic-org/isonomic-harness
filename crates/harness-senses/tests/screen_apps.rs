// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_apps` and the names the model writes for apps.

mod support;

use harness_core::kits::computer_errors::NO_APP;
use harness_senses::screen::fake::Win;
use harness_senses::screen::*;
use support::*;

// T-CMP-03-2
#[test]
fn screen_apps_ends_with_permission_line() {
    let b = bed(scene());
    let t = text(&b.run("screen_apps", input(&[])));
    assert!(
        t.ends_with("\nPermissions: accessibility yes, screen recording yes, input events yes.")
    );
    let st = DeskStatus {
        accessibility: Permit::Denied,
        screen_recording: Permit::Granted,
        post_events: Permit::Unknown,
    };
    let denied = bed(scene().permits(st));
    let t = text(&denied.run("screen_apps", input(&[])));
    let want = "(apps cannot be listed)\nPermissions: accessibility no, screen recording yes, input events unknown.";
    assert_eq!(t, want);
}

// T-CMP-22-1
#[test]
fn screen_apps_lists_front_first_with_states() {
    let mut ideas = Win::new(app(NOTES, "Notes"), "Ideas", &[]);
    ideas.place = WindowPlace::Minimized;
    let desk = scene().window(ideas).excluded("org.example.keys");
    let desk = desk.window(Win::new(app("org.example.keys", "Keys"), "Bank login", &[]));
    let desk = desk.window(Win::new(app("org.example.notes2", "Notes"), "", &[]));
    let b = bed(desk);
    let done = b.run("screen_apps", input(&[]));
    let want = [
        FIRST,
        "Notes (front): \"Shopping\" 800x600, \"Ideas\" (minimized)",
        "Mail: \"Inbox\" 800x600",
        "Keys (excluded; not read)",
        "Notes (2): \"\" 800x600",
        "Permissions: accessibility yes, screen recording yes, input events yes.",
    ];
    assert_eq!(text(&done), want.join("\n"));
    let one = text(&b.run("screen_apps", input(&[("app", s("Notes (2)"))])));
    assert!(one.contains("\nNotes: \"\" 800x600\n"), "{one}");
    let installed = bed(scene().installed(app("org.example.maps", "Maps")));
    let t = text(&installed.run("screen_apps", input(&[("app", s("Maps"))])));
    assert!(t.contains("Maps (not running)"), "{t}");
}

// T-CMP-22-2
#[test]
fn unknown_app_suggests_nearest_name() {
    let b = bed(scene());
    let done = b.run("screen_read", input(&[("app", s("Nots"))]));
    assert_eq!(code(&done), Some(NO_APP));
    assert_eq!(text(&done), "No app named \"Nots\". Did you mean Notes?");
    let far = b.run("screen_read", input(&[("app", s("Calendar"))]));
    assert_eq!(text(&far), "No app named \"Calendar\".");
    let by_id = b.run("screen_read", input(&[("app", s("ORG.EXAMPLE.MAIL"))]));
    assert!(text(&by_id).contains("App: Mail."));
    assert!(b.desk.sent().is_empty());
}
