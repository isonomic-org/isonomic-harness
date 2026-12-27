// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Flags from events other than results: what enters a session without a
//! tool call. A turn a capture started holds what was heard, which is
//! both private and from outside. Flags are never cleared.

use harness_core::Event;
use harness_policy::Flags;

/// Set the flags `event` raises on its own.
pub(crate) fn from_event(flags: &mut Flags, event: &Event) {
    if let Event::TurnStart(t) = event {
        if harness_log::history::outside::is_capture(&t.cause) {
            flags.private = true;
            flags.untrusted = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_core::{Cause, TurnStart};

    // T-PRM-02-1 (the capture row; the context rows wait for the context
    // fields of the screen, instruction and transcript packages)
    #[test]
    fn a_turn_a_capture_started_sets_both_flags() {
        let start = |cause| Event::TurnStart(TurnStart { cause, wake: None });
        let mut f = Flags::default();
        from_event(&mut f, &start(Cause::User));
        assert!(!f.private && !f.untrusted);
        from_event(&mut f, &start(Cause::Other("capture".into())));
        assert!(f.private && f.untrusted);
    }
}
