// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Picture scaling and coordinate spaces. A picture of a window is never
//! enlarged; a pixel of it maps to a point in the window and back; a
//! region is given in the pixels of the window's current picture.

use super::{Recognised, Region};
use crate::{SenseError, SenseResult};
use harness_core::kits::computer_errors::{BAD_INPUT, OUT_OF_BOUNDS};

/// The long edge of a stored picture.
pub const LONG_EDGE: u32 = 1280;
/// The long edge under a small result cap.
pub const LONG_EDGE_SMALL: u32 = 768;
/// The shortest side of a region.
pub const REGION_MIN: u32 = 16;

/// The stored size and scale of a picture of `native` pixels: the scale
/// is `min(1, long_edge / longest side)`, each side is rounded, halves up,
/// and at least 1.
pub fn scaled(native: (u32, u32), long_edge: u32) -> (u32, u32, f64) {
    let (w, h) = native;
    let longest = w.max(h).max(1);
    if longest <= long_edge {
        return (w.max(1), h.max(1), 1.0);
    }
    let side = |n: u32| {
        let n = (2 * u64::from(n) * u64::from(long_edge) + u64::from(longest))
            / (2 * u64::from(longest));
        (n as u32).max(1)
    };
    (side(w), side(h), f64::from(long_edge) / f64::from(longest))
}

/// A picture pixel as a point in the window: its centre, scaled.
/// `computer.out_of_bounds` when outside the picture.
pub fn to_window(
    at: (u32, u32),
    picture: (u32, u32),
    window: (u32, u32),
) -> SenseResult<(f64, f64)> {
    let ((x, y), (pw, ph), (ww, wh)) = (at, picture, window);
    if x >= pw || y >= ph {
        return Err(SenseError::new(
            OUT_OF_BOUNDS,
            format!("{x},{y} is outside the picture ({pw} by {ph})."),
        ));
    }
    let along = |p: u32, of: u32, to: u32| (f64::from(p) + 0.5) * f64::from(to) / f64::from(of);
    Ok((along(x, pw, ww), along(y, ph, wh)))
}

/// A point in the window as the pixel of a picture that holds it, at most
/// the picture's size minus 1.
pub fn to_picture(point: (f64, f64), picture: (u32, u32), window: (u32, u32)) -> (u32, u32) {
    let back = |p: f64, of: u32, to: u32| {
        let v = (p * f64::from(of) / f64::from(to.max(1))).floor().max(0.0);
        (v as u32).min(of.saturating_sub(1))
    };
    (
        back(point.0, picture.0, window.0),
        back(point.1, picture.1, window.1),
    )
}

/// A whole number without sign.
fn whole(text: &str) -> Option<u32> {
    let t = text.trim();
    let digits = !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| t.parse().ok()).flatten()
}

/// `"640,400"` as a pixel: two whole numbers without sign, spaces allowed
/// around the comma, one leading `@` allowed. `None` when it is not one.
pub fn parse_point(text: &str) -> Option<(u32, u32)> {
    let t = text.trim();
    let t = t.strip_prefix('@').unwrap_or(t);
    let (x, y) = t.split_once(',')?;
    Some((whole(x)?, whole(y)?))
}

/// `"x,y,w,h"`: four whole numbers, `w` and `h` at least 16, inside
/// `picture`. `computer.bad_input` or `computer.out_of_bounds`.
pub fn parse_region(text: &str, picture: (u32, u32)) -> SenseResult<Region> {
    let parts: Vec<Option<u32>> = text.split(',').map(whole).collect();
    let [Some(x), Some(y), Some(w), Some(h)] = parts[..] else {
        return Err(SenseError::new(
            BAD_INPUT,
            "A region is four whole numbers: x,y,w,h.",
        ));
    };
    if w < REGION_MIN || h < REGION_MIN {
        return Err(SenseError::new(BAD_INPUT, "A region is at least 16 by 16."));
    }
    let region = Region { x, y, w, h };
    inside(region, picture)?;
    Ok(region)
}

/// `computer.out_of_bounds` when `r` does not lie inside `picture`.
pub(crate) fn inside(r: Region, picture: (u32, u32)) -> SenseResult<()> {
    let fits = |at: u32, len: u32, of: u32| at.checked_add(len).is_some_and(|end| end <= of);
    match fits(r.x, r.w, picture.0) && fits(r.y, r.h, picture.1) {
        true => Ok(()),
        false => Err(SenseError::new(
            OUT_OF_BOUNDS,
            format!(
                "The region must lie inside the picture ({} by {}).",
                picture.0, picture.1
            ),
        )),
    }
}

/// `r` grown by 10% of its width and height on each side, clipped to
/// `picture`.
pub fn padded(r: Region, picture: (u32, u32)) -> Region {
    let (dx, dy) = (r.w / 10, r.h / 10);
    let x = r.x.saturating_sub(dx);
    let y = r.y.saturating_sub(dy);
    let right = (r.x + r.w + dx).min(picture.0);
    let bottom = (r.y + r.h + dy).min(picture.1);
    Region {
        x,
        y,
        w: right - x,
        h: bottom - y,
    }
}

/// Recognised boxes in reading order: by rows, a box joining the row whose
/// first box is within `tolerance` of its `y`; rows top to bottom, each by
/// `x`. Indexes into `boxes`.
pub fn reading_order(boxes: &[Recognised], tolerance: u32) -> Vec<usize> {
    let mut sorted: Vec<usize> = (0..boxes.len()).collect();
    sorted.sort_by_key(|i| (boxes[*i].y, boxes[*i].x));
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for i in sorted {
        match rows.last_mut() {
            Some(row) if boxes[i].y.abs_diff(boxes[row[0]].y) <= tolerance => row.push(i),
            _ => rows.push(vec![i]),
        }
    }
    rows.into_iter()
        .flat_map(|mut row| {
            row.sort_by_key(|i| boxes[*i].x);
            row
        })
        .collect()
}

/// A recognised box of a region picture, in the pixels of the full
/// picture: `padded` is the region as taken, `stored` its stored size.
pub(crate) fn from_region(b: (u32, u32), padded: Region, stored: (u32, u32)) -> (u32, u32) {
    let along = |p: u32, at: u32, len: u32, of: u32| {
        at + ((f64::from(p) + 0.5) * f64::from(len) / f64::from(of.max(1))).floor() as u32
    };
    (
        along(b.0, padded.x, padded.w, stored.0),
        along(b.1, padded.y, padded.h, stored.1),
    )
}
