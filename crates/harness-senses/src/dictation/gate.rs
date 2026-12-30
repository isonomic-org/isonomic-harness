// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Two rules a speech worker runs on sound: whether a capture held speech
//! at all (rule 7.10.4), and how long the microphone stays open after the
//! stop so the last word is not cut (rule 7.7).

/// A `Heard::Level` under this is quiet for the silence limit (7.12.5).
pub const QUIET_LEVEL: u8 = 10;

/// Loud enough for speech in any room, in dBFS.
const LOUD: i8 = -50;
/// The least a quiet voice reaches, in dBFS.
const QUIET: i8 = -66;
/// How far over the room's floor a quiet voice stands.
const OVER_FLOOR: i16 = 12;
/// How many 30 ms windows in a row a quiet voice lasts (180 ms).
const RUN: usize = 6;

/// Whether a capture held speech (rule 7.10.4). `windows`: the level of
/// each 30 ms window in whole dBFS (0 is full scale). True when a window
/// is at least -50, or when six windows in a row are each at least -66 and
/// 12 over the floor, the value at a fifth of the sorted windows.
/// `quiet_voice` changes nothing in this version.
pub fn speech_present(windows: &[i8], quiet_voice: bool) -> bool {
    let _ = quiet_voice;
    if windows.iter().any(|w| *w >= LOUD) {
        return true;
    }
    let mut sorted = windows.to_vec();
    sorted.sort_unstable();
    let Some(floor) = sorted.get(sorted.len() / 5).copied() else {
        return false;
    };
    let voiced = |w: &i8| *w >= QUIET && i16::from(*w) >= i16::from(floor) + OVER_FLOOR;
    let mut run = 0;
    windows.iter().any(|w| {
        run = if voiced(w) { run + 1 } else { 0 };
        run >= RUN
    })
}

/// The smoothed speech flags: short gaps inside speech are speech, short
/// bursts are quiet (rule 7.7.1).
fn smoothed(frames: &[bool]) -> Vec<bool> {
    let mut f = frames.to_vec();
    let runs = |f: &[bool]| {
        let mut out: Vec<(bool, usize, usize)> = Vec::new();
        for (i, v) in f.iter().enumerate() {
            match out.last_mut() {
                Some((w, _, end)) if w == v => *end = i + 1,
                _ => out.push((*v, i, i + 1)),
            }
        }
        out
    };
    let gaps = runs(&f);
    for (k, (speech, start, end)) in gaps.iter().enumerate() {
        let inside = k > 0 && k + 1 < gaps.len();
        if !speech && inside && end - start <= 2 {
            f[*start..*end].iter_mut().for_each(|v| *v = true);
        }
    }
    for (speech, start, end) in runs(&f) {
        if speech && end - start < 5 {
            f[start..end].iter_mut().for_each(|v| *v = false);
        }
    }
    f
}

/// When the release tail ends, in milliseconds after the stop (rule 7.7).
/// `frames`: one flag per 20 ms frame after the stop, true for speech;
/// frames past the slice are quiet. The tail ends at the first time from
/// `base` at which the eight frames before it are quiet, and at `max` at
/// the latest.
pub fn tail_end(frames: &[bool], tail_ms: (u16, u16)) -> u16 {
    const FRAME: u16 = 20;
    const QUIET_FRAMES: usize = 8;
    let (base, max) = (tail_ms.0, tail_ms.1.max(tail_ms.0));
    let f = smoothed(frames);
    let speech = |i: usize| f.get(i).copied().unwrap_or(false);
    let mut t = base.div_ceil(FRAME) * FRAME;
    while t < max {
        let end = usize::from(t / FRAME);
        if (end.saturating_sub(QUIET_FRAMES)..end).all(|i| !speech(i)) {
            return t;
        }
        t += FRAME;
    }
    max
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
