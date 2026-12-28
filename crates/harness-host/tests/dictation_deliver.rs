// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A dictation's text on its way into another app: the typing grant is
//! asked again, the clipboard and the text around the cursor never reach
//! the log, paste last takes its own token, and the model cleans up only
//! when it is quick enough.

#[path = "captures/bench.rs"]
mod bench;

use bench::*;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_host::user_actions::Target;
use harness_host::*;
use harness_senses::dictation::sink::InsertMethod as Method;

/// A dictation that said `text`, as far as its stop.
fn said(b: &Bench, text: &str) -> CaptureId {
    let id = b.start().unwrap();
    b.hear(final_(0, 1_900, text));
    b.m.advance(2_000);
    id
}

fn log_text(b: &Bench) -> String {
    serde_json::to_string(&b.m.log(&b.s)).unwrap()
}

fn redeliver(
    b: &Bench,
    id: &CaptureId,
    token: &UserActionToken,
) -> Result<CaptureDelivered, HostError> {
    let host = &b.m.host;
    b.m.block_on(host.redeliver_capture(&b.app, &b.s, id, token))
}

fn redeliver_token(b: &Bench, id: &CaptureId) -> UserActionToken {
    let target = Target::Redeliver {
        capture: id.clone(),
    };
    b.m.action_token(&b.app, &b.s, target)
}

/// T-DIC-14-3
#[test]
fn typing_grant_rechecked_before_insert() {
    let b = bench();
    let id = said(&b, "hello");
    b.faults.focus.shut();
    b.stop(&id, false).unwrap();
    b.m.grants.revoke(&"voice".into(), &cursor());
    b.faults.focus.open();
    b.m.run();
    assert!(b.hand.inserts().is_empty());
    let done = &b.delivered()[0];
    assert_eq!(done.outcome, DeliveryOutcome::Refused);
    let why = &done.error.as_ref().unwrap().code;
    assert_eq!(why, errors::CAPTURE_NOT_GRANTED);
}

/// T-DIC-16-4
#[test]
fn clipboard_content_never_logged() {
    let b = bench();
    b.hand
        .clipboard(Some("SECRET-OLD-CLIP"))
        .force(Method::Paste);
    let id = said(&b, "we ship on friday");
    b.stop(&id, false).unwrap();
    let done = &b.delivered()[0];
    assert_eq!(done.method, Some(Method::Paste));
    assert!(!log_text(&b).contains("SECRET-OLD-CLIP"));
    let audit = b.m.host.activity(&b.m.caller(&b.m.shell_token()), None);
    let audit = b.m.block_on(audit).unwrap();
    let row = audit.iter().find(|r| r.kind == "capture.delivered");
    // The outcome, method and count only: never the text, app or field.
    let chars = done.text.as_deref().unwrap().chars().count();
    let want = format!("inserted by paste, {chars} characters");
    assert_eq!(row.expect("audited").detail, want);
    let audit = format!("{audit:?}");
    assert!(!audit.contains("SECRET-OLD-CLIP"));
    assert!(!audit.to_lowercase().contains("friday") && !audit.contains("Mail"));
}

/// T-DIC-23-4
#[test]
fn cursor_context_not_logged() {
    let b = bench();
    b.hand.field("ZQXJ|KVWY");
    let id = said(&b, "hello");
    b.stop(&id, false).unwrap();
    let done = &b.delivered()[0];
    assert!(done
        .text
        .as_deref()
        .unwrap()
        .to_lowercase()
        .contains("hello"));
    let log = log_text(&b);
    for secret in ["ZQXJ", "KVWY", "\"J\"", "\"K\""] {
        assert!(!log.contains(secret), "{secret}");
    }
}

/// T-DIC-19-1
#[test]
fn redeliver_needs_its_own_token() {
    let b = bench();
    let id = said(&b, "hello");
    b.secure(true);
    b.stop(&id, false).unwrap();
    assert_eq!(b.delivered()[0].outcome, DeliveryOutcome::Refused);
    b.hand
        .set_focus(focus_in("com.example.notes", "f9", false))
        .field("|");
    let capture = b.token();
    assert_eq!(
        redeliver(&b, &id, &capture.unwrap()),
        Err(HostError::MissingUserAction)
    );
    let token = redeliver_token(&b, &id);
    let done = redeliver(&b, &id, &token).unwrap();
    assert!(done.redelivery);
    assert_eq!(done.outcome, DeliveryOutcome::Inserted);
    // The tail the listener heard after the stop is part of it.
    assert_eq!(b.typed(), "Hello see you there. ");
    assert_eq!(b.delivered().len(), 2);
    assert_eq!(
        redeliver(&b, &id, &token),
        Err(HostError::MissingUserAction)
    );
}

/// T-DIC-19-2
#[test]
fn redeliver_refused_for_cancelled_and_old_captures() {
    let b = bench();
    // Cancelled while it was being finished.
    let cancelled = said(&b, "never mind");
    b.faults.focus.shut();
    b.stop(&cancelled, false).unwrap();
    b.stop(&cancelled, true).unwrap();
    b.faults.focus.open();
    b.m.run();
    assert_eq!(b.delivered()[0].outcome, DeliveryOutcome::Cancelled);
    // Delivered 601 seconds ago.
    let old = said(&b, "an old one");
    b.stop(&old, false).unwrap();
    b.m.advance(601_000);
    let typed = b.hand.inserts().len();
    let token = redeliver_token(&b, &cancelled);
    assert_eq!(
        code(redeliver(&b, &cancelled, &token)),
        errors::CAPTURE_CANCELLED
    );
    let token = redeliver_token(&b, &old);
    assert_eq!(code(redeliver(&b, &old, &token)), errors::CAPTURE_TOO_OLD);
    assert_eq!(b.hand.inserts().len(), typed);
}

/// T-DIC-25-3
#[test]
fn auto_uses_model_only_within_1500_ms() {
    for (rates, model) in [
        (Some((400_000, 40_000)), true),
        (Some((13_000, 3_000)), false),
        (None, false),
    ] {
        let b = bench();
        b.m.model.set_speed(rates);
        b.m.model.text("Hello there, how are you?");
        // The session reads the rates as it loads: a new one.
        let made =
            b.m.host
                .create_session(&b.app, &"dictation".into(), Default::default());
        let s = b.m.block_on(made).unwrap();
        let kind = CaptureKind::Dictation;
        let token = b.m.capture_action(&b.app, &s, kind, &[CaptureSource::Mic]);
        let started = b.m.host.start_capture(&b.app, &s, dictation(), Some(token));
        let id = b.m.block_on(started).unwrap();
        b.hear(final_(0, 1_900, "hello there how are you"));
        b.m.advance(2_000);
        let stop = b.m.host.stop_capture(&b.app, &s, &id, stopped(false));
        b.m.block_on(stop).unwrap();
        b.m.run();
        let log = b.m.log(&s);
        let done = log.iter().find_map(|e| match &e.event {
            Event::CaptureDelivered(d) => Some(d.clone()),
            _ => None,
        });
        let done = done.expect("delivered");
        let want = if model { Polish::Model } else { Polish::Rules };
        assert_eq!(done.polish, Some(want), "{rates:?}");
        assert_eq!(b.m.model.seen().len(), usize::from(model), "{rates:?}");
    }
}

/// T-DIC-38-1
#[test]
fn no_audio_bytes_in_log_or_attachments() {
    let b = bench();
    let id = said(&b, "we ship on friday");
    b.stop(&id, false).unwrap();
    for e in b.m.log(&b.s) {
        let line = serde_json::to_string(&e).unwrap();
        assert!(line.len() < 4_096, "{line}");
        assert!(!line.contains("audio/"), "{line}");
        assert!(line.chars().all(|c| !c.is_control() || c == '\n'), "{line}");
    }
}
