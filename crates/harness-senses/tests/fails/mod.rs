// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The message a contract suite fails with, for the canaries.

use harness_core::contract::with_wait_limit;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

/// Run `suite`, which must fail, and give its message.
pub fn failure(suite: impl FnOnce()) -> String {
    let run = || with_wait_limit(Duration::from_millis(50), suite);
    let payload = catch_unwind(AssertUnwindSafe(run)).expect_err("the suite must fail");
    *payload.downcast::<String>().expect("a text")
}
