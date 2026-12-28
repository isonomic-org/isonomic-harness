// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Flags from events other than results: what enters a session without a
//! tool call. A helper starts with the flags its start names. A turn a
//! capture started holds what was heard, which is
//! both private and from outside. Flags are never cleared.

use harness_core::Event;
use harness_policy::Flags;

/// Set the flags `event` raises on its own.
pub(crate) fn from_event(flags: &mut Flags, event: &Event) {
    // A helper starts with its parent's flags.
    if let Event::SessionStart(s) = event {
        let start = s.flags.unwrap_or_default();
        flags.private |= start.private;
        flags.untrusted |= start.untrusted;
    }
    if let Event::TurnStart(t) = event {
        if harness_log::history::outside::is_capture(&t.cause) {
            flags.private = true;
            flags.untrusted = true;
        }
    }
    // Instruction files placed: private, and from outside unless the
    // person marked them as their own (MEM-27.3).
    if let Event::System(s) = event {
        // A notice that quotes outside content (revision 10).
        flags.untrusted |= s.untrusted;
        // The screen part: private, and from outside.
        if s.context.as_ref().is_some_and(|c| c.screen.is_some()) {
            flags.private = true;
            flags.untrusted = true;
        }
        for e in s.context.iter().flat_map(|c| &c.instructions) {
            flags.private |= e.shown > 0;
            flags.untrusted |= e.untrusted();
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
        let start = |cause| {
            Event::TurnStart(TurnStart {
                cause,
                wake: None,
                capture: None,
                fresh: false,
            })
        };
        let mut f = Flags::default();
        from_event(&mut f, &start(Cause::User));
        assert!(!f.private && !f.untrusted);
        from_event(&mut f, &start(Cause::Other("capture".into())));
        assert!(f.private && f.untrusted);
    }
}
