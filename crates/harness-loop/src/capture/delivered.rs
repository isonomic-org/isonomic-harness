// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is written of a text that was not typed, or may not be.

use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;

/// What became of a text that was not typed as asked, by the error's code.
fn outcome_of(code: &str) -> DeliveryOutcome {
    match code {
        errors::TYPING_UNFINISHED | errors::CAPTURE_INTERRUPTED => DeliveryOutcome::Unknown,
        errors::TYPING_FAILED | errors::SENSES_UNAVAILABLE | errors::SENSES_UNSUPPORTED => {
            DeliveryOutcome::Failed
        }
        _ => DeliveryOutcome::Refused,
    }
}

/// The `capture.delivered` of a text that was not typed, or may not be.
pub(super) fn untyped(
    capture: CaptureId,
    app: Option<AppRef>,
    text: String,
    error: Option<ErrorInfo>,
) -> CaptureDelivered {
    let blank = text.trim().is_empty();
    let outcome = match &error {
        Some(e) if !blank => outcome_of(&e.code),
        _ => DeliveryOutcome::Empty,
    };
    CaptureDelivered {
        capture: capture.clone(),
        app,
        method: None,
        chars: (outcome != DeliveryOutcome::Unknown).then_some(0),
        outcome: outcome.clone(),
        polish: (!blank).then_some(Polish::Rules),
        text: (!blank).then_some(text),
        error: error.filter(|_| !blank),
        ..CaptureDelivered::new(capture, outcome)
    }
}

pub(super) fn interrupted() -> ErrorInfo {
    ErrorInfo::new(
        errors::CAPTURE_INTERRUPTED,
        "The capture was interrupted before it was finished.",
    )
}
