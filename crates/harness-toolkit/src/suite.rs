// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this crate's contract suites share.

use harness_core::contract::Tally;

/// Run `case` as the case `name` of `t` and give back what it returns,
/// for a suite whose cases go on from what an earlier case left.
pub(crate) fn step<T>(t: &mut Tally, name: &'static str, case: impl FnOnce() -> T) -> T {
    let mut out = None;
    t.case(name, || out = Some(case()));
    out.expect("a case that ran gives its value")
}
