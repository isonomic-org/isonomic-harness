// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The computer bench with presets that put the screen in the context
//! and allow a screen watch, and helpers to send with the flag, read the
//! context records and run a watch.

#![allow(dead_code)]

use super::computer_bench::*;
use harness_core::capture::{CaptureKind, CaptureSource};
use harness_core::screen::ScreenNote;
use harness_core::*;
use harness_host::*;
use harness_loop::CaptureSpec;

/// An interactive preset with `[context] screen = mode` that may run a
/// screen watch, with the computer kit.
pub fn screen_preset(id: &str, mode: &str) -> String {
    let base = preset(id, "interactive", "supervised");
    let base = base.replace(
        "[post_turn]",
        "[capture]\nkinds = [\"screen_watch\"]\n[post_turn]",
    );
    format!("{base}[context]\nscreen = \"{mode}\"\n")
}

/// The bench with the presets `off`, `on_ask` and `watch`.
pub fn screen_bench() -> Bench {
    with_desk(scene())
}

/// The same over `desk`.
pub fn with_desk(desk: harness_senses::screen::fake::ScriptedDesktop) -> Bench {
    let b = bench_with(desk, Default::default(), None);
    for mode in ["off", "on_ask", "watch"] {
        let put = b.m.host.put_preset(&b.a, screen_preset(mode, mode));
        b.m.block_on(put).unwrap();
    }
    b
}

/// The person sends `text`, with the screen when `screen`; the model
/// answers `Seen.`.
pub fn send(b: &Bench, s: &SessionId, screen: bool) {
    send_as(b, &b.a.clone(), s, screen).unwrap();
}

pub fn send_as(b: &Bench, c: &Caller, s: &SessionId, screen: bool) -> Result<Accepted, HostError> {
    b.m.model.text("Seen.");
    let input = Input {
        content: vec![Block::text("What is this?")],
        screen,
        ..Input::default()
    };
    let sent = b.m.block_on(b.m.host.send(c, s, input));
    b.m.run();
    sent
}

/// The context records of the session, in order.
pub fn contexts(b: &Bench, s: &SessionId) -> Vec<System> {
    let log = b.m.log(s).into_iter();
    log.filter_map(|e| match e.event {
        Event::System(x) if x.origin == SystemOrigin::Context => Some(x),
        _ => None,
    })
    .collect()
}

/// The screen notes of the context records, in order.
pub fn notes(b: &Bench, s: &SessionId) -> Vec<ScreenNote> {
    let all = contexts(b, s).into_iter();
    all.filter_map(|c| c.context?.screen.map(|n| *n)).collect()
}

/// The last context record.
pub fn last_context(b: &Bench, s: &SessionId) -> RequestContext {
    contexts(b, s)
        .pop()
        .and_then(|c| c.context)
        .unwrap_or_default()
}

/// Start a screen watch with a fresh token.
pub fn watch(b: &Bench, s: &SessionId) -> Result<CaptureId, HostError> {
    let token =
        b.m.capture_action(&b.a, s, CaptureKind::ScreenWatch, &[CaptureSource::Screen]);
    let spec = CaptureSpec {
        kind: CaptureKind::ScreenWatch,
        sources: vec![CaptureSource::Screen],
        role: None,
        language: None,
        vocabulary: Vec::new(),
        title: None,
        dictation: None,
    };
    let started = b.m.host.start_capture(&b.a, s, spec, Some(token));
    let id = b.m.block_on(started);
    b.m.run();
    id
}

/// Stop a capture as the person.
pub fn stop(b: &Bench, s: &SessionId, capture: &CaptureId) {
    let stopped =
        b.m.host
            .stop_capture(&b.a, s, capture, StopInput::default());
    b.m.block_on(stopped).unwrap();
    b.m.run();
}

/// The `capture.end` events of the session.
pub fn ends(b: &Bench, s: &SessionId) -> Vec<harness_core::capture::CaptureEnd> {
    let log = b.m.log(s).into_iter();
    log.filter_map(|e| match e.event {
        Event::CaptureEnd(c) => Some(c),
        _ => None,
    })
    .collect()
}

/// Every audit record as one text.
pub fn audit_text(b: &Bench) -> String {
    let all =
        b.m.block_on(b.m.host.activity(&Caller::shell(), None))
            .unwrap();
    let all = all.iter().map(|r| format!("{} {}", r.kind, r.detail));
    all.collect::<Vec<_>>().join("\n")
}

/// A View of `chat`.
pub fn view(b: &Bench) -> Caller {
    b.m.caller(&b.m.app_token("chat", AppKind::View))
}
