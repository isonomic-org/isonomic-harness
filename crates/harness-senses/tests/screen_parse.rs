// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parsing what the model writes: points, regions, chords, scrolls, sizes
//! and step lines; and the scaling of pictures.

use harness_core::kits::computer_errors::{BAD_INPUT, BAD_KEY, OUT_OF_BOUNDS};
use harness_senses::screen::geometry::{
    parse_point, parse_region, scaled, to_picture, to_window, LONG_EDGE, LONG_EDGE_SMALL,
};
use harness_senses::screen::keys::{parse_chord, parse_resize, parse_scroll, Direction, Modifier};
use harness_senses::screen::steps::parse_step;
use harness_senses::screen::{Region, ScreenAction};

struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n.max(1)
    }
}

// T-CMP-11-1
#[test]
fn scale_never_enlarges_and_caps_long_edge() {
    let (w, h, s) = scaled((2880, 1800), 1280);
    assert_eq!((w, h), (1280, 800));
    assert!((s - 0.4444).abs() < 0.0001);
    assert_eq!(scaled((600, 400), 1280), (600, 400, 1.0));
    let (w, h, s) = scaled((5, 4000), 1280);
    assert_eq!((w, h), (2, 1280));
    assert!((s - 0.32).abs() < 1e-9);
}

// T-CMP-11-2
#[test]
fn picture_point_round_trips() {
    let mut g = Lcg(11);
    for _ in 0..500 {
        let native = (1 + g.below(8000) as u32, 1 + g.below(8000) as u32);
        let edge = [LONG_EDGE_SMALL, LONG_EDGE][g.below(2) as usize];
        let (pw, ph, _) = scaled(native, edge);
        let window = (native.0.div_ceil(2), native.1.div_ceil(2));
        let px = (g.below(u64::from(pw)) as u32, g.below(u64::from(ph)) as u32);
        let at = to_window(px, (pw, ph), window).unwrap();
        assert_eq!(to_picture(at, (pw, ph), window), px);
    }
}

// T-CMP-11-3
#[test]
fn point_on_the_edge_is_out_of_bounds() {
    let e = to_window((1280, 10), (1280, 800), (960, 600)).unwrap_err();
    assert_eq!(e.code, OUT_OF_BOUNDS);
    assert_eq!(e.message, "1280,10 is outside the picture (1280 by 800).");
    assert!(to_window((1279, 799), (1280, 800), (960, 600)).is_ok());
}

// T-CMP-11-4
#[test]
fn centre_of_1280_by_800_maps_to_window_centre() {
    let at = to_window((640, 400), (1280, 800), (960, 600)).unwrap();
    assert_eq!(at, (960.0 * 640.5 / 1280.0, 600.0 * 400.5 / 800.0));
    assert_eq!(at, (480.375, 300.375));
    assert_eq!(parse_point(" @640 , 400 "), Some((640, 400)));
    assert_eq!(parse_point("640,-4"), None);
}

// T-CMP-14-1
#[test]
fn region_parses_four_integers_only() {
    let want = Region {
        x: 300,
        y: 80,
        w: 200,
        h: 120,
    };
    assert_eq!(parse_region("300,80,200,120", (1280, 800)), Ok(want));
    assert_eq!(parse_region("300, 80, 200, 120", (1280, 800)), Ok(want));
    for bad in ["300,80,200", "-1,0,20,20", "1.5,0,20,20"] {
        assert_eq!(
            parse_region(bad, (1280, 800)).unwrap_err().code,
            BAD_INPUT,
            "{bad}"
        );
    }
    let small = parse_region("0,0,15,40", (1280, 800)).unwrap_err();
    assert_eq!(small.message, "A region is at least 16 by 16.");
    let out = parse_region("1200,700,200,200", (1280, 800)).unwrap_err();
    assert_eq!(out.code, OUT_OF_BOUNDS);
    assert_eq!(
        out.message,
        "The region must lie inside the picture (1280 by 800)."
    );
}

// T-CMP-18-1
#[test]
fn scroll_text_parses_direction_and_count() {
    assert_eq!(parse_scroll("down"), Ok((Direction::Down, 3)));
    assert_eq!(parse_scroll("down 5"), Ok((Direction::Down, 5)));
    assert_eq!(parse_scroll("left 10"), Ok((Direction::Left, 10)));
    for bad in ["down 11", "sideways", "5"] {
        assert_eq!(parse_scroll(bad).unwrap_err().code, BAD_INPUT, "{bad}");
    }
}

// T-CMP-21-1
#[test]
fn chord_spellings_canonicalise() {
    for text in ["Cmd+S", "command-s", "s+cmd"] {
        let c = parse_chord(text).unwrap();
        assert_eq!(
            (c.modifiers.as_slice(), c.key.as_str()),
            (&[Modifier::Cmd][..], "s")
        );
        assert_eq!(c.canonical(), "cmd+s");
    }
    let c = parse_chord("CTRL+alt+Delete").unwrap();
    assert_eq!(c.modifiers, [Modifier::Ctrl, Modifier::Option]);
    assert_eq!(c.key, "delete");
    assert_eq!(parse_chord("down x3").unwrap().canonical(), "down x3");
    assert_eq!(parse_chord("cmd++").unwrap().canonical(), "cmd++");
    assert_eq!(parse_chord("cmd+-").unwrap().canonical(), "cmd+-");
    assert_eq!(
        parse_chord("a+b").unwrap_err().message,
        "One key per chord."
    );
}

// T-CMP-21-4
#[test]
fn parse_chord_never_panics() {
    let mut g = Lcg(21);
    let pieces = [
        "cmd", "+", "-", "x", " ", "a", "é", "ctrl", "1", "20", "\u{0}", "esc", "x99",
    ];
    for _ in 0..10_000 {
        let mut text = String::new();
        while text.len() < g.below(65) as usize {
            text.push_str(pieces[g.below(pieces.len() as u64) as usize]);
        }
        if let Err(e) = parse_chord(&text) {
            assert!([BAD_KEY, BAD_INPUT].contains(&e.code), "{text:?}");
        }
    }
}

// T-CMP-23-2
#[test]
fn resize_parses_and_bounds() {
    assert_eq!(parse_resize("800x600"), Ok((800, 600)));
    assert_eq!(parse_resize("800 x 600"), Ok((800, 600)));
    for bad in ["100x100", "800"] {
        assert_eq!(parse_resize(bad).unwrap_err().code, BAD_INPUT, "{bad}");
    }
}

// T-CMP-30-1
#[test]
fn steps_parse_action_target_text() {
    let step = |line: &str| {
        let s = parse_step(line).unwrap();
        (s.action, s.target, s.text)
    };
    let some = |t: &str| Some(t.to_owned());
    assert_eq!(
        step("click e7"),
        (ScreenAction::Click, some("e7"), "".into())
    );
    assert_eq!(
        step("type e2 Milk and eggs"),
        (ScreenAction::Type, some("e2"), "Milk and eggs".into())
    );
    assert_eq!(step("key cmd+s"), (ScreenAction::Key, None, "cmd+s".into()));
    assert_eq!(
        step("scroll down 5"),
        (ScreenAction::Scroll, None, "down 5".into())
    );
    let (action, target, text) = step("click @640,400");
    assert_eq!((action, text.as_str()), (ScreenAction::Click, ""));
    assert_eq!(parse_point(&target.unwrap()), Some((640, 400)));
    for bad in ["open Notes", "fly e1"] {
        assert_eq!(parse_step(bad).unwrap_err().code, BAD_INPUT, "{bad}");
    }
    let drag = parse_step("drag e2 e5").unwrap();
    assert_eq!((drag.target, drag.to), (some("e2"), some("e5")));
}
