// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `[capture]`: what a preset's sessions may record.

use crate::file::CaptureFile;
use crate::validate::Check;
use crate::{CaptureSettings, SCREEN_WATCH_MAX_S};
use harness_core::capture::CaptureKind;
use harness_core::SessionClass;

/// The speech models' roles, best first.
const ROLES: &[&str] = &["accurate", "fast", "wide"];

const KINDS: &[(&str, CaptureKind)] = &[
    ("dictation", CaptureKind::Dictation),
    ("voice_input", CaptureKind::VoiceInput),
    ("meeting", CaptureKind::Meeting),
    ("screen_watch", CaptureKind::ScreenWatch),
];

/// The shortest longest screen watch, in seconds.
const SCREEN_WATCH_MIN_S: i64 = 60;

pub(crate) fn settings(c: &mut Check, f: &CaptureFile, class: &SessionClass) -> CaptureSettings {
    let mut kinds: Vec<CaptureKind> = Vec::new();
    for (i, k) in f.kinds.iter().enumerate() {
        let path = format!("capture.kinds[{i}]");
        match c.pick(&path, k, KINDS) {
            Some(k) if kinds.contains(&k) => c.warn(&path, "is listed twice"),
            Some(k) => kinds.push(k),
            None => {}
        }
    }
    if !kinds.is_empty() && *class != SessionClass::Interactive {
        c.error("capture.kinds", "only an interactive session may record");
    }
    let mut roles: Vec<String> = Vec::new();
    for (i, r) in f.roles.iter().flatten().enumerate() {
        let path = format!("capture.roles[{i}]");
        if !ROLES.contains(&r.as_str()) {
            c.error(&path, format!("\"{r}\" is not a speech model's role"));
        } else if roles.contains(r) {
            c.warn(&path, format!("\"{r}\" is listed twice"));
        } else {
            roles.push(r.clone());
        }
    }
    match &f.roles {
        None => roles = ROLES.iter().map(|r| r.to_string()).collect(),
        Some(named) if named.is_empty() => c.error("capture.roles", "names no speech model"),
        Some(_) => {}
    }
    CaptureSettings {
        kinds,
        roles,
        max_ms: c.limit("capture.max_ms", f.max_ms),
        screen_watch_max: watch_max(c, f.screen_watch_max),
    }
}

/// `[capture] screen_watch_max`: 60 to 43,200 seconds.
fn watch_max(c: &mut Check, v: Option<i64>) -> u32 {
    let most = i64::from(SCREEN_WATCH_MAX_S);
    match v {
        None => SCREEN_WATCH_MAX_S,
        Some(s) if (SCREEN_WATCH_MIN_S..=most).contains(&s) => s as u32,
        Some(_) => {
            let m = format!("must be from {SCREEN_WATCH_MIN_S} to {most} seconds");
            c.error("capture.screen_watch_max", m);
            SCREEN_WATCH_MAX_S
        }
    }
}
