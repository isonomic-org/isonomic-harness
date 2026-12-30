// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! senses-glance: a preset that puts the screen in the context on ask.
//! Turn 1 sends the screen: the editor's part, cut, with a hidden key.
//! Turn 2 sends the same screen, written in two lines. Turn 3 comes from a
//! View, so no glance is taken. Turn 4's glance times out. Then a screen
//! watch runs and is stopped after five glances (revision 13).

use super::build::*;
use crate::recorder::{Ctx, Recorder};
use harness_core::capture::*;
use harness_core::screen::{ScreenNote, SCREEN_HEADER};
use harness_core::*;

const PROMPT: &str = "You help with what is on the person's screen.";

/// The note of the editor's glance; its text is the part.
fn note(r: &Recorder) -> ScreenNote {
    let mut lines = vec![
        SCREEN_HEADER.to_owned(),
        "App: \"Editor\". Window: \"plan.md\".".to_owned(),
        "Selected: \"the second step\"".to_owned(),
    ];
    for i in 1..=11 {
        lines.push(format!("text \"step {i} of the plan\""));
    }
    lines.push("text \"key: [hidden]\"".to_owned());
    lines.push("(cut: 12 of 40 lines shown)".to_owned());
    let text = lines.join("\n");
    ScreenNote {
        app: "Editor".into(),
        bundle: "org.example.editor".into(),
        window: "plan.md".into(),
        source: "tree".into(),
        bytes: text.len() as u32,
        hash: "5f0c2a9e1b7d3c40".into(),
        unchanged: false,
        excluded: false,
        redacted: 1,
        at: r.now(),
        text,
    }
}

/// One turn: the person's words, the context, a reply.
fn turn(r: &mut Recorder, s: &mut Ctx, said: &str, screen: RequestContext, part: Option<&str>) {
    r.advance(20_000);
    r.turn(s, Cause::User, None);
    r.user(s, said);
    r.context_screen(s, screen, part);
    r.step(s, Purpose::Reply, None);
    r.reply(s, text("Here is what I see."), StopReason::End, None);
    r.end_step(s, StepOutcome::Complete);
    r.end_turn(s, TurnStop::Done, None);
}

pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "glance", Profile::Standard);
    r.preset_prompt(&mut s, PROMPT);

    let first = note(&r);
    let part = first.text.clone();
    let screen = |n: ScreenNote| RequestContext {
        screen: Some(Box::new(n)),
        ..Default::default()
    };
    turn(
        &mut r,
        &mut s,
        "What is this step?",
        screen(first),
        Some(&part),
    );

    let mut again = note(&r);
    again.text = again.unchanged_text();
    again.bytes = again.text.len() as u32;
    again.unchanged = true;
    let two = again.text.clone();
    turn(&mut r, &mut s, "And now?", screen(again), Some(&two));

    let skipped = RequestContext {
        screen_skipped: Some("caller".into()),
        ..Default::default()
    };
    turn(&mut r, &mut s, "From the viewer.", skipped, None);

    let failed = RequestContext {
        screen_failed: Some("senses.timeout".into()),
        ..Default::default()
    };
    let line = "The screen could not be read: timed out.";
    turn(&mut r, &mut s, "What about this?", failed, Some(line));

    watch(&mut r, &s);
    r.finish()
}

/// A screen watch the person starts and stops; it belongs to no turn.
fn watch(r: &mut Recorder, s: &Ctx) {
    let mut at = s.clone();
    (at.turn, at.step) = (None, None);
    r.advance(5_000);
    let start = CaptureStart {
        capture: CaptureId::from("cap_0001"),
        kind: CaptureKind::ScreenWatch,
        sources: vec![CaptureSource::Screen],
        role: None,
        language: None,
        title: None,
        by: Decider {
            scope: DeciderScope::App,
            app: Some(AppId::from("chat")),
        },
        slow: false,
        system_scope: None,
        system_path: None,
        scope_fallback: false,
        mic_mode: None,
        device: None,
        device_fallback: false,
        channel: None,
        vocabulary_cut: false,
    };
    r.emit(&at, Event::CaptureStart(start));
    r.advance(90_000);
    let end = CaptureEnd {
        capture: CaptureId::from("cap_0001"),
        reason: CaptureStop::Stopped,
        duration_ms: 90_000,
        speech_ms: 0,
        segments: 0,
        lost_ms: None,
        dropped: None,
        cut: None,
        glances: Some(5),
        paused_ms: None,
        error: None,
        gap_ms: None,
        corrected: None,
        mic_modes: Vec::new(),
        mic_modes_more: false,
        languages: Vec::new(),
        ready_ms: None,
        empty: None,
        evidence: None,
    };
    r.emit(&at, Event::CaptureEnd(end));
}
