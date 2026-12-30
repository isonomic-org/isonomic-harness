// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every error code this crate defines, in one list, so a test can hold
//! them in a snapshot: a code is model-facing text.

use crate::kits::{browser_errors, connection_errors, files_errors, tool_errors, web_errors};
use crate::{components, policy_codes, runtime, senses, shell};

/// Every error code constant of the kit errors modules, of the component
/// limits, of the runtime, of the senses, of tool calls, of
/// connection calls, of permission refusals, of the agents package and of
/// the computer kit, sorted, each once.
pub fn all_codes() -> Vec<&'static str> {
    let lists: [&[&str]; 19] = [
        policy_codes::ALL,
        files_errors::ALL,
        web_errors::ALL,
        browser_errors::ALL,
        shell::errors::ALL,
        components::CODES,
        runtime::errors::ALL,
        senses::errors::ALL,
        tool_errors::ALL,
        connection_errors::ALL,
        crate::kits::memory::memory_errors::ALL,
        crate::kits::memory::sessions_errors::ALL,
        crate::kits::agents::errors::ALL,
        crate::kits::media::media_errors::ALL,
        crate::kits::media::notify_errors::ALL,
        crate::kits::documents::documents_errors::ALL,
        crate::attach::attach_errors::ALL,
        crate::feedback::feedback_errors::ALL,
        crate::kits::computer_errors::ALL,
    ];
    let mut codes: Vec<&'static str> = lists.concat();
    codes.sort_unstable();
    codes.dedup();
    codes
}
