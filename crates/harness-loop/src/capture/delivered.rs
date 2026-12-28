// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What became of a dictation's text, by the sink's answer (rule
//! DIC-19.1), and the notice that goes with it (rule DIC-08.2).

use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;

/// The outcome of a text the sink did not insert, by the error's code:
/// `kept` when there was nowhere to type it, `failed` when typing broke,
/// `refused` for every other refusal.
pub fn outcome_of(code: &str) -> DeliveryOutcome {
    match code {
        errors::TYPING_NO_FIELD | errors::SENSES_UNAVAILABLE => DeliveryOutcome::Kept,
        errors::TYPING_FAILED | errors::TYPING_BUSY => DeliveryOutcome::Failed,
        _ => DeliveryOutcome::Refused,
    }
}

/// The notice an outcome shows, if any.
pub(super) fn notice_of(outcome: &DeliveryOutcome) -> Option<&'static str> {
    match outcome {
        DeliveryOutcome::Refused | DeliveryOutcome::Kept | DeliveryOutcome::Failed => {
            Some("not_inserted")
        }
        DeliveryOutcome::Unconfirmed => Some("unconfirmed"),
        DeliveryOutcome::Copied => Some("copied"),
        _ => None,
    }
}

pub(super) fn interrupted() -> ErrorInfo {
    ErrorInfo::new(
        errors::CAPTURE_INTERRUPTED,
        "The capture was interrupted before it was finished.",
    )
}
