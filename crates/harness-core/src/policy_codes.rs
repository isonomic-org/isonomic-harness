// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The codes of permission refusals (`docs/permissions.md`). The capture
//! codes and `senses.not_permitted` are [`crate::senses::errors`]'; they
//! are named here too so that one place lists what a refusal can say.

pub use crate::senses::errors::{
    CAPTURE_BUSY, CAPTURE_CALLER, CAPTURE_CLASS, CAPTURE_NOT_GRANTED, CAPTURE_PRESET,
    SENSES_NOT_PERMITTED,
};

/// A deny rule matched.
pub const POLICY_DENIED: &str = "policy.denied";
/// A deny rule exists for the tool and its input could not be read.
pub const POLICY_UNREADABLE: &str = "policy.unreadable";
/// The session cannot ask the person.
pub const POLICY_UNATTENDED: &str = "policy.unattended";
/// Too many refused actions in this turn.
pub const POLICY_BREAKER: &str = "policy.breaker";
/// An approval would show more than 64 KiB.
pub const APPROVAL_TOO_LARGE: &str = "approval.too_large";
/// An interceptor refused the call.
pub const INTERCEPTOR_DENIED: &str = "interceptor.denied";
/// The recording notice could not be shown, so the capture did not start.
pub const CAPTURE_NO_INDICATOR: &str = "capture.no_indicator";
/// The on-screen notice could not be shown, so nothing was done.
pub const COMPUTER_NO_INDICATOR: &str = "computer.no_indicator";

/// The values of meta `permission` on a `senses.not_permitted` result:
/// which system permission is missing.
pub const OS_PERMISSIONS: &[&str] = &[
    "accessibility",
    "screen_recording",
    "microphone",
    "system_audio",
    "input",
];

/// Every code this module defines (not the ones it names from the senses).
pub const ALL: &[&str] = &[
    POLICY_DENIED,
    POLICY_UNREADABLE,
    POLICY_UNATTENDED,
    POLICY_BREAKER,
    APPROVAL_TOO_LARGE,
    INTERCEPTOR_DENIED,
    CAPTURE_NO_INDICATOR,
    COMPUTER_NO_INDICATOR,
];
