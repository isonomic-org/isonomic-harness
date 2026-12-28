// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_read`: the header and lines, the caps, refs per app, `find`,
//! changes, recognised text and the screen-recording hint.

mod support;

use harness_core::kits::computer_errors::CANNOT;
use harness_core::{CallId, Value};
use harness_senses::screen::contract::wait;
use harness_senses::screen::fake::Win;
use harness_senses::screen::*;
use harness_tools::ResultStore;
use support::*;

fn read(b: &Bed, pairs: &[(&str, Value)]) -> harness_tools::ToolDone {
    b.run("screen_read", input(pairs))
}

fn long_window(lines: usize, width: usize) -> Win {
    let rows: Vec<String> = (0..lines)
        .map(|i| format!("  row \"{i:04} {}\"", "x".repeat(width)))
        .collect();
    let mut all = vec!["window \"Big\"".to_owned()];
    all.extend(rows);
    let refs: Vec<&str> = all.iter().map(String::as_str).collect();
    Win::new(app("org.example.big", "Big"), "Big", &refs)
}

// T-CMP-04-1
#[test]
fn screen_read_formats_header_and_lines() {
    let b = bed(scene());
    let done = read(&b, &[]);
    let want = [
        FIRST,
        "App: Notes. Window: \"Shopping\" (tree). Other apps: Mail.",
        "window \"Shopping\"",
        "  button \"New\" [ref=e1]",
        "  textbox \"Title\" = \"Milk\" (focused) [ref=e2]",
        "  text \"2 items\"",
    ];
    assert_eq!(text(&done), want.join("\n"));
    assert_eq!(meta(&done, "untrusted"), Some(&Value::from(true)));
    assert_eq!(meta(&done, "source"), Some(&Value::from("tree")));
    assert_eq!(meta(&done, "state"), Some(&Value::from(1_u64)));
    assert_eq!(meta(&done, "app"), Some(&Value::from(NOTES)));
    let mail = read(&b, &[("app", s("mail.app"))]);
    assert!(text(&mail).contains("App: Mail. Window: \"Inbox\" (tree). Other apps: Notes."));
}

// T-CMP-04-3
#[test]
fn result_fits_cap_and_says_what_was_left_out() {
    let b = bed(scene().window(long_window(300, 1)).front("org.example.big"));
    let done = read(&b, &[]);
    let t = text(&done);
    assert!(
        t.ends_with("(51 more lines: use find)"),
        "{}",
        &t[t.len() - 80..]
    );
    assert_eq!(meta(&done, "shown"), Some(&Value::from(250_u64)));
    b.cap.set(Some(2_000));
    let small = read(&b, &[]);
    let t = text(&small);
    assert!(t.len() <= 2_000);
    assert!(t.ends_with("(241 more lines: use find)"), "{t}");
    let lines = harness_senses::screen::lines::Caps::of(Some(2_000)).lines;
    assert_eq!(lines, 60);
}

// T-CMP-05-2
#[test]
fn states_are_kept_per_app() {
    let b = bed(scene());
    assert_eq!(meta(&read(&b, &[]), "state"), Some(&Value::from(1_u64)));
    assert_eq!(
        meta(&read(&b, &[("app", s("Mail"))]), "state"),
        Some(&Value::from(2_u64))
    );
    let point = |r: &str| text(&b.run("screen_point", input(&[("ref", s(r))])));
    assert_eq!(point("e2"), "Pointed at row \"Hello\".");
    read(&b, &[("app", s("notes"))]);
    assert_eq!(point("e2"), "Pointed at textbox \"Title\".");
    assert_eq!(point("e1"), "Pointed at button \"New\".");
}

// T-CMP-05-3
#[test]
fn recognised_refs_only_take_pointer_actions() {
    let mut win = Win::new(app("org.example.game", "Game"), "Level 2", &[]);
    win.no_tree = Some(vec![Recognised {
        text: "Start".into(),
        x: 40,
        y: 20,
    }]);
    let b = bed(scene().window(win).front("org.example.game"));
    let t = text(&read(&b, &[]));
    assert!(t.contains("App: Game. Window: \"Level 2\" (recognised)."));
    assert!(t.ends_with("text \"Start\" [ref=o1]"));
    let typed = b.run(
        "screen_act",
        input(&[("action", s("type")), ("ref", s("o1")), ("text", s("hi"))]),
    );
    assert_eq!(code(&typed), Some(CANNOT));
    assert_eq!(text(&typed), "Recognised text can only be clicked.");
    assert!(b
        .ask(
            "screen_act",
            input(&[("action", s("click")), ("ref", s("o1"))])
        )
        .is_ok());
    assert!(b.desk.sent().is_empty());
}

// T-CMP-06-1
#[test]
fn cut_read_keeps_its_whole_text_for_result_read() {
    let b = bed(scene()
        .window(long_window(200, 60))
        .front("org.example.big"));
    b.cap.set(Some(4_096));
    let done = read(&b, &[]);
    let t = text(&done);
    assert!(t.len() <= 4_096);
    assert!(t.contains("use result_read"));
    assert_eq!(meta(&done, "truncated"), Some(&Value::from(true)));
    let kept = wait(b.results.read(&b.session, &CallId::new("call_1"))).unwrap();
    assert!(kept.contains("row \"0199"));
    assert!(kept.starts_with(FIRST));
}

// T-CMP-06-2
#[test]
fn find_keeps_matches_and_ancestors() {
    let b = bed(scene());
    let t = text(&read(&b, &[("find", s("MILK"))]));
    let want = [
        FIRST,
        "App: Notes. Window: \"Shopping\" (tree). Other apps: Mail.",
        "window \"Shopping\"",
        "  textbox \"Title\" = \"Milk\" (focused) [ref=e2]",
    ];
    assert_eq!(t, want.join("\n"));
}

// T-CMP-06-3
#[test]
fn find_without_a_match_says_so() {
    let b = bed(scene());
    let t = body(&text(&read(&b, &[("find", s("save"))])));
    assert!(
        t.ends_with("\nNo line contains \"save\" (of 4 lines)."),
        "{t}"
    );
    let long = "x".repeat(201);
    let bad = read(&b, &[("find", s(&long))]);
    assert_eq!(text(&bad), "find is at most 200 characters.");
}

// T-CMP-07-2
#[test]
fn diff_falls_back_to_whole_window_over_half() {
    let b = bed(scene());
    let changes = |b: &Bed| text(&read(b, &[("changes", Value::from(true))]));
    let first = changes(&b);
    assert!(first.contains("(whole window)"));
    assert_eq!(changes(&b), "No change.");
    let mut lines: Vec<String> = [
        "window \"Shopping\"",
        "  button \"New\"",
        "  textbox \"Title\" = \"Bread\" (focused)",
        "  text \"2 items\"",
    ]
    .map(String::from)
    .into();
    b.desk.change(NOTES, lines.clone());
    let small = body(&changes(&b));
    assert!(
        small.starts_with("Changes in Notes \"Shopping\": 0 added, 1 changed, 0 removed."),
        "{small}"
    );
    assert!(small.ends_with("~ textbox \"Title\" = \"Bread\" (focused) [ref=e2]"));
    lines.truncate(1);
    lines.extend(["  text \"a\"", "  text \"b\"", "  text \"c\""].map(String::from));
    b.desk.change(NOTES, lines);
    let whole = body(&changes(&b));
    assert!(
        whole.starts_with(
            "App: Notes. Window: \"Shopping\" (tree). Other apps: Mail.\n(whole window)\n"
        ),
        "{whole}"
    );
}

// T-CMP-08-3
#[test]
fn no_recording_permission_adds_hint_line() {
    let denied = DeskStatus {
        accessibility: Permit::Granted,
        screen_recording: Permit::Denied,
        post_events: Permit::Granted,
    };
    let b = bed(scene().permits(denied));
    let t = text(&read(&b, &[]));
    assert!(t.ends_with("\n(this window exposes little text; allow screen recording to read it)"));
    let full = bed(scene());
    assert!(!text(&read(&full, &[])).contains("exposes little text"));
}

// T-CMP-08-4
#[test]
fn recognised_read_stores_no_picture() {
    let mut win = Win::new(app("org.example.game", "Game"), "Level 2", &[]);
    win.no_tree = Some(Vec::new());
    let b = bed(scene().window(win).front("org.example.game"));
    let done = read(&b, &[]);
    let t = text(&done);
    assert!(t.contains("Window: \"Level 2\" (recognised)."));
    assert!(t.ends_with("\n(no text found in the picture)"));
    assert!(b.desk.blobs(&b.session).is_empty());
    assert!(b.kit.pictures(&b.session).is_empty());
    assert_eq!(done.content.len(), 1);
}
