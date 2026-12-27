// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Per-call deadlines: the default of each kind of tool, the bounds of an
//! engine-set connection deadline, and the text of a timeout.

use harness_core::kits::connectors::connection_spec;
use harness_core::kits::runtime::RESULT_READ;
use harness_core::{Effect, ToolKind, ToolSpec};

/// Default for a kit tool that only reads, and for `result_read`.
pub const READ_MS: u64 = 30_000;
/// Default for a connection call.
pub const CONNECTION_MS: u64 = 60_000;
/// The least an engine-set connection deadline may be.
pub const CONNECTION_MIN_MS: u64 = 1_000;
/// The most an engine-set connection deadline may be.
pub const CONNECTION_MAX_MS: u64 = 600_000;
/// Time a stopped call gets to settle.
pub const GRACE_MS: u64 = 2_000;

/// Whether every effect of the spec only reads or takes content in.
fn only_reads(spec: &ToolSpec) -> bool {
    let reading = [Effect::ReadsPrivateData, Effect::IngestsUntrustedContent];
    !spec.effects.is_empty() && spec.effects.iter().all(|e| reading.contains(e))
}

/// The deadline of a call: the tool's own when it gives one above 0, else
/// 30 s for `result_read` and for a kit tool that only reads, 60 s for a
/// connection tool, else `None`.
pub fn deadline_for(spec: &ToolSpec, own: Option<u64>) -> Option<u64> {
    if let Some(ms) = own.filter(|ms| *ms > 0) {
        return Some(ms);
    }
    if spec.kind != ToolKind::Engine {
        return None;
    }
    if connection_spec(&spec.name).is_some() {
        return Some(CONNECTION_MS);
    }
    let kit_read = spec.scope.is_some() && only_reads(spec);
    (spec.name == RESULT_READ || kit_read).then_some(READ_MS)
}

/// An engine-set connection deadline, clamped to 1 s to 10 min.
pub fn clamp_connection(ms: u64) -> u64 {
    ms.clamp(CONNECTION_MIN_MS, CONNECTION_MAX_MS)
}

/// The text of a timeout result, `ms` the deadline.
pub fn timeout_text(spec: &ToolSpec, ms: u64) -> String {
    let secs = ms / 1_000;
    let tail = match only_reads(spec) {
        true => "Nothing was changed.",
        false => "It may or may not have had an effect.",
    };
    format!(
        "{} did not finish in {secs} s and was stopped. {tail}",
        spec.name
    )
}
