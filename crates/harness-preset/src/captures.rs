// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `[capture]`: what a preset's sessions may record.

use crate::file::CaptureFile;
use crate::validate::Check;
use harness_core::capture::{CaptureKind, EchoCancel, SpokenLevel};
use harness_core::SessionClass;
use harness_policy::capture::longest;

/// What the preset's sessions may record (`docs/captures.md`): nothing by
/// default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureSettings {
    /// `[capture] kinds`: `dictation`, `voice_input`, `meeting`,
    /// `screen_watch`.
    pub kinds: Vec<harness_core::capture::CaptureKind>,
    /// `[capture] roles`: the speech models to use, best first; the first
    /// one the machine has is taken.
    pub roles: Vec<String>,
    /// `[capture] max_ms`: a shorter longest time than the kind's own
    /// (`harness_policy::capture::longest`).
    pub max_ms: Option<u64>,
    /// `[capture] screen_watch_max`: the longest screen watch, in seconds,
    /// from 60 to [`SCREEN_WATCH_MAX_S`].
    pub screen_watch_max: u32,
    /// `[capture] partials`: ask for live partial text where allowed.
    pub partials: bool,
    /// `[capture] avoid_bluetooth_input`: a meeting prefers a wired
    /// microphone.
    pub avoid_bluetooth_input: bool,
    /// `[capture] echo_cancel`: echo handling when a capture asks none;
    /// `None` for the kind's own.
    pub echo_cancel: Option<harness_core::capture::EchoCancel>,
    /// `[capture] vad_start`: speech starts at this probability, percent.
    pub vad_start: u8,
    /// `[capture] vad_end`: silence is under this probability, percent.
    pub vad_end: u8,
    /// `[capture] target`: which focus read a dictation's text is for.
    pub target: CaptureTarget,
    /// `[capture] deliver`: type a dictation's text, or put it on the
    /// clipboard.
    pub deliver: Delivery,
    /// `[capture] spoken`: which spoken commands run.
    pub spoken: SpokenLevel,
    /// `[capture] polish`: how a dictation's text is cleaned up.
    pub polish: PolishMode,
    /// `[capture] redeliver_ms`: how long a dictation may be inserted
    /// again, 0 to 86,400,000.
    pub redeliver_ms: u64,
}

/// `[capture] target`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureTarget {
    /// The focus read as the person stops.
    #[default]
    Stop,
    /// The focus read as the capture starts.
    Start,
}

/// `[capture] deliver`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delivery {
    /// Typed into the field.
    #[default]
    Insert,
    /// Put on the clipboard.
    Copy,
}

/// `[capture] polish` (rule DIC-25.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PolishMode {
    /// The rules only.
    #[default]
    Rules,
    /// A model when its estimate is at most 1,500 ms.
    Auto,
    /// A model always.
    Model,
}

/// How long a dictation may be inserted again by default: 10 minutes.
const REDELIVER_MS: u64 = 600_000;
/// The longest `redeliver_ms`: a day.
const REDELIVER_MAX_MS: i64 = 86_400_000;

impl Default for CaptureSettings {
    fn default() -> Self {
        CaptureSettings {
            kinds: Vec::new(),
            roles: Vec::new(),
            max_ms: None,
            screen_watch_max: SCREEN_WATCH_MAX_S,
            partials: true,
            avoid_bluetooth_input: true,
            echo_cancel: None,
            vad_start: 50,
            vad_end: 35,
            target: CaptureTarget::Stop,
            deliver: Delivery::Insert,
            spoken: SpokenLevel::Layout,
            polish: PolishMode::Rules,
            redeliver_ms: REDELIVER_MS,
        }
    }
}

/// The longest screen watch, in seconds: twelve hours.
pub const SCREEN_WATCH_MAX_S: u32 = 43_200;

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
    let echo = [
        ("auto", EchoCancel::Auto),
        ("on", EchoCancel::On),
        ("off", EchoCancel::Off),
    ];
    let echo_cancel = f.echo_cancel.as_ref();
    let echo_cancel = echo_cancel.and_then(|e| c.pick("capture.echo_cancel", e, &echo));
    let vad_start = percent(c, "capture.vad_start", f.vad_start, 50, 90);
    let vad_end = percent(c, "capture.vad_end", f.vad_end, 35, vad_start);
    let max_ms = c.limit("capture.max_ms", f.max_ms);
    for (kind, name) in [
        (CaptureKind::Dictation, "dictation"),
        (CaptureKind::VoiceInput, "voice input"),
    ] {
        let most = longest(&kind);
        if kinds.contains(&kind) && max_ms.is_some_and(|ms| ms > most) {
            let m = format!("max_ms is over {most}, the longest a {name} may run");
            c.error("capture.max_ms", m);
        }
    }
    let target = [
        ("stop", CaptureTarget::Stop),
        ("start", CaptureTarget::Start),
    ];
    let deliver = [("insert", Delivery::Insert), ("copy", Delivery::Copy)];
    let spoken = [
        ("layout", SpokenLevel::Layout),
        ("all", SpokenLevel::All),
        ("off", SpokenLevel::Off),
    ];
    let polish = [
        ("rules", PolishMode::Rules),
        ("auto", PolishMode::Auto),
        ("model", PolishMode::Model),
    ];
    let redeliver_ms = match f.redeliver_ms {
        None => REDELIVER_MS,
        Some(ms) if (0..=REDELIVER_MAX_MS).contains(&ms) => ms as u64,
        Some(_) => {
            let m = format!("must be from 0 to {REDELIVER_MAX_MS} milliseconds");
            c.error("capture.redeliver_ms", m);
            REDELIVER_MS
        }
    };
    CaptureSettings {
        target: choose(c, "capture.target", &f.target, &target).unwrap_or_default(),
        deliver: choose(c, "capture.deliver", &f.deliver, &deliver).unwrap_or_default(),
        spoken: choose(c, "capture.spoken", &f.spoken, &spoken).unwrap_or(SpokenLevel::Layout),
        polish: choose(c, "capture.polish", &f.polish, &polish).unwrap_or_default(),
        redeliver_ms,
        kinds,
        roles,
        max_ms,
        screen_watch_max: watch_max(c, f.screen_watch_max),
        partials: f.partials.unwrap_or(true),
        avoid_bluetooth_input: f.avoid_bluetooth_input.unwrap_or(true),
        echo_cancel,
        vad_start,
        vad_end,
    }
}

/// One of `table`'s names, when the key is given.
fn choose<T: Clone>(
    c: &mut Check,
    path: &str,
    v: &Option<String>,
    table: &[(&str, T)],
) -> Option<T> {
    v.as_ref().and_then(|v| c.pick(path, v, table))
}

/// A voice activity threshold: a percent from 10 to `most`.
fn percent(c: &mut Check, path: &str, v: Option<i64>, default: u8, most: u8) -> u8 {
    match v {
        None => default.min(most),
        Some(p) if (10..=i64::from(most)).contains(&p) => p as u8,
        Some(_) => {
            c.error(path, format!("must be a percent from 10 to {most}"));
            default.min(most)
        }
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
