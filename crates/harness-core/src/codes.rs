// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every error code this crate defines, in one list, so a test can hold
//! them in a snapshot: a code is model-facing text.

use crate::kits::{browser_errors, files_errors, web_errors};
use crate::{components, runtime, senses, shell};

/// Every error code constant of the kit errors modules, of the component
/// limits, of the runtime and of the senses, sorted, each once.
pub fn all_codes() -> Vec<&'static str> {
    let lists: [&[&str]; 7] = [
        files_errors::ALL,
        web_errors::ALL,
        browser_errors::ALL,
        shell::errors::ALL,
        components::CODES,
        runtime::errors::ALL,
        senses::errors::ALL,
    ];
    let mut codes: Vec<&'static str> = lists.concat();
    codes.sort_unstable();
    codes.dedup();
    codes
}
