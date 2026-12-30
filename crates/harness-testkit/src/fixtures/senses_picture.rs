// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! senses-picture and senses-picture-vision: one session written twice,
//! for a model that reads no images and for one that does. Notes is read,
//! then pictured (p1, an attachment with its recognised text), then a
//! region of it (p2 of p1); a click at a point of p1 asks with that point;
//! the next picture is the same as p1. A model that reads images is sent
//! the newest two pictures by reference; the other gets their text.

use super::build::*;
use super::kits_web::{again, asked, close, finished, items, open, ran, Ask};
use super::senses_screen::{act, input, meta, offered, read_notes, session, FIRST};
use crate::recorder::{Ctx, Recorder};
use harness_core::*;

/// A picture's result: its text, its attachment and its meta.
fn picture(
    r: &mut Recorder,
    s: &mut Ctx,
    (id, fields): (&str, Value),
    (n, blob, size): (u64, &str, (u32, u32)),
    (header, from): (&str, Option<&str>),
) {
    let line = "text \"Total 42\" @310,96";
    let out = format!("{FIRST}\n{header}\n{line}");
    let attachment = Attachment {
        blob: BlobId::from(blob),
        name: format!("screen-p{n}.jpg"),
        media_type: "image/jpeg".into(),
        bytes: u64::from(size.0) * u64::from(size.1) / 8,
        text: Some(format!("{FIRST}\nTotal 42")),
        width: Some(size.0),
        height: Some(size.1),
    };
    let scale = if from.is_some() { 1.0 } else { 0.8 };
    let mut facts = vec![
        ("blob", Value::from(blob)),
        ("height", Value::from(u64::from(size.1))),
        ("lines", Value::from(1u64)),
        ("picture", Value::from(format!("p{n}"))),
        ("scale", Value::from(scale)),
        ("width", Value::from(u64::from(size.0))),
    ];
    facts.extend(from.map(|p| ("region_of", Value::from(p))));
    let m = meta("screen", true, facts);
    r.call(
        s,
        call(id, &super::kits_web::spec("screen_look"), fields, None),
    );
    let mut done = ToolResult {
        meta: Some(m),
        ..result(id, ToolOutcome::Ok, text(&out))
    };
    done.content.push(Block::Attachment(attachment));
    r.result(s, done, 120);
}

/// The events of one session, for a model with `vision` or without.
pub fn record(vision: bool) -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = session(&mut r, vision);
    open(
        &mut r,
        &mut s,
        "What is the total in my notes?",
        Some(offered()),
        false,
    );
    read_notes(&mut r, &mut s, "cal_0001");
    again(&mut r, &mut s);
    picture(
        &mut r,
        &mut s,
        ("cal_0002", input([("app", "Notes")])),
        (1, "blb_0001", (1280, 960)),
        (
            "Picture p1: Notes \"Shopping\", 1280x960 px, scale 0.80, attachment blb_0001.",
            None,
        ),
    );
    again(&mut r, &mut s);
    picture(
        &mut r,
        &mut s,
        ("cal_0003", input([("region", "200,60,320,80")])),
        (2, "blb_0002", (480, 120)),
        (
            "Picture p2 (region 200,60,320,80 of p1; coordinates stay those of p1): Notes \"Shopping\", 480x120 px, attachment blb_0002.",
            Some("p1"),
        ),
    );
    close(&mut r, &mut s, "The total is 42.");

    open(&mut r, &mut s, "Click the total.", None, false);
    let at = input([("action", "click"), ("ref", "310,96")]);
    let preview = items([
        ("App", "Notes (org.example.notes)"),
        ("Window", "Shopping"),
        ("Point", "at 310,96 in picture p1"),
        ("Action", "Click"),
        ("Route", "may bring the app to the front"),
        ("Warning", "This may bring Notes to the front."),
    ]);
    let ask: Ask<'_> = act("cal_0004", at, preview);
    asked(&mut r, &mut s, ask, Decision::Allow, None);
    let route = "by events, in the background";
    let out = format!("Clicked at 310,96 in picture p1 ({route}).\nNothing changed on screen.");
    let facts = [
        ("action", Value::from("click")),
        ("at", Value::from("310,96")),
        ("picture", Value::from("p1")),
        ("ran", Value::from(1u64)),
        ("refound", Value::from(false)),
        ("route", Value::from(route)),
        ("state", Value::from(2u64)),
    ];
    finished(&mut r, &mut s, "cal_0004", &out, meta("app", false, facts));
    again(&mut r, &mut s);
    let same = [("same_as", Value::from("p1"))];
    let fields = input([("app", "Notes")]);
    let m = meta("screen", false, same);
    ran(
        &mut r,
        &mut s,
        "cal_0005",
        "screen_look",
        fields,
        "Same as picture p1.",
        m,
    );
    close(&mut r, &mut s, "Clicked it; nothing on screen changed.");
    r.finish()
}
