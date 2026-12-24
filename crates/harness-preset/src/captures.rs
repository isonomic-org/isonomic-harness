// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `[capture]`: what a preset's sessions may record.

use crate::file::CaptureFile;
use crate::validate::Check;
use crate::CaptureSettings;
use harness_core::capture::CaptureKind;
use harness_core::SessionClass;

/// The speech models' roles, best first.
const ROLES: &[&str] = &["accurate", "fast", "wide"];

const KINDS: &[(&str, CaptureKind)] = &[
    ("dictation", CaptureKind::Dictation),
    ("voice_input", CaptureKind::VoiceInput),
    ("meeting", CaptureKind::Meeting),
];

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
    }
}
