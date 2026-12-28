// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `screen_look`: pictures, their numbers and attachments, the same
//! picture twice, regions, and points in a picture.

mod support;

use harness_core::kits::computer_errors::NO_PICTURE;
use harness_core::{Block, Value};
use harness_senses::screen::fake::ScriptedDesktop;
use harness_senses::screen::Recognised;
use support::*;

fn pictured() -> ScriptedDesktop {
    let total = Recognised {
        text: "Total 42".into(),
        x: 310,
        y: 96,
    };
    scene().picture(NOTES, "blb_p1", 7, vec![total])
}

fn look(b: &Bed, pairs: &[(&str, Value)]) -> harness_tools::ToolDone {
    b.run("screen_look", input(pairs))
}

// T-CMP-10-1
#[test]
fn screen_look_header_and_attachment_for_text_model() {
    let b = bed(pictured());
    let done = look(&b, &[("app", s("Notes"))]);
    let want = [
        FIRST,
        "Picture p1: Notes \"Shopping\", 1280x960 px, scale 0.80, attachment blb_p1.",
        "text \"Total 42\" @310,96",
    ];
    assert_eq!(text(&done), want.join("\n"));
    let Some(Block::Attachment(a)) = done.content.get(1) else {
        panic!("no attachment")
    };
    assert_eq!(a.name, "screen-p1.jpg");
    assert_eq!(a.media_type, "image/jpeg");
    let attached = format!("{FIRST}\nTotal 42");
    assert_eq!(a.text.as_deref(), Some(attached.as_str()));
    assert_eq!((a.width, a.height), (Some(1280), Some(960)));
    assert_eq!(meta(&done, "picture"), Some(&Value::from("p1")));
    let screen = text(&look(&b, &[("app", s("screen"))]));
    assert!(
        screen.contains("Picture p2: the main display, "),
        "{screen}"
    );
}

// T-CMP-12-2
#[test]
fn identical_picture_is_not_resent_twice_at_most() {
    let b = bed(pictured());
    let said: Vec<String> = (0..4)
        .map(|_| text(&look(&b, &[("app", s("Notes"))])))
        .collect();
    assert!(said[0].contains("Picture p1:"));
    assert_eq!(said[1], "Same as picture p1.");
    assert_eq!(said[2], "Same as picture p1.");
    assert!(said[3].contains("Picture p2:"), "{}", said[3]);
    let kept: Vec<String> = b
        .desk
        .blobs(&b.session)
        .iter()
        .map(|x| x.as_str().to_owned())
        .collect();
    assert_eq!(kept, vec!["blb_p1".to_owned(), "blb_p1.4".to_owned()]);
    assert_eq!(b.kit.pictures(&b.session).len(), 2);
}

// T-CMP-14-3
#[test]
fn region_header_keeps_full_picture_space() {
    let b = bed(pictured());
    b.run("screen_read", input(&[]));
    look(&b, &[("app", s("Notes"))]);
    let done = look(&b, &[("app", s("Notes")), ("region", s("300,80,200,120"))]);
    let t = body(&text(&done));
    let head = "Picture p2 (region 300,80,200,120 of p1; coordinates stay those of p1): Notes \"Shopping\", 300x180 px, attachment blb_p1.2.";
    assert_eq!(t, format!("{head}\ntext \"Total 42\" @528,145"));
    assert_eq!(meta(&done, "region_of"), Some(&Value::from("p1")));
    let click = b
        .ask(
            "screen_act",
            input(&[("action", s("click")), ("ref", s("640,400"))]),
        )
        .unwrap();
    let point = click.preview.iter().find(|i| i.label == "Point").unwrap();
    assert_eq!(point.value, "at 640,400 in picture p1");
    let screen = look(&b, &[("app", s("screen")), ("region", s("0,0,20,20"))]);
    assert_eq!(
        text(&screen),
        "A region needs a window, not the whole display."
    );
}

// T-CMP-17-1
#[test]
fn click_at_needs_a_current_picture() {
    let b = bed(pictured());
    b.run("screen_read", input(&[]));
    let refused = b.run(
        "screen_act",
        input(&[("action", s("click")), ("ref", s("640,400"))]),
    );
    assert_eq!(code(&refused), Some(NO_PICTURE));
    assert_eq!(text(&refused), "Look at the window first.");
    look(&b, &[]);
    let outside = b.run(
        "screen_act",
        input(&[("action", s("click")), ("ref", s("1280,10"))]),
    );
    assert_eq!(
        text(&outside),
        "1280,10 is outside the picture (1280 by 960)."
    );
    let done = b.run(
        "screen_act",
        input(&[("action", s("click")), ("ref", s("640,480"))]),
    );
    assert!(
        text(&done).starts_with("Clicked at 640,480 in picture p1 (by events, in the background)."),
        "{}",
        text(&done)
    );
    assert_eq!(meta(&done, "picture"), Some(&Value::from("p1")));
    assert_eq!(b.desk.sent().len(), 1);
}
