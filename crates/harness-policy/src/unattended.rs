// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sessions with no one to ask: an autonomous or delegated session has no
//! person at hand, so a call that would ask is refused instead, and the
//! model is told so in its context.

use crate::Verdict;
use harness_core::SessionClass;

/// What the model reads when a call would ask and no one can answer.
pub const NO_ONE_TEXT: &str =
    "This session cannot ask the person. Do it another way, or report that it needs approval.";
/// The context line of such a session.
pub const CONTEXT_LINE: &str = "Approvals are off here: an action that needs approval is refused.";

/// The verdict for a session of this class: an ask becomes a denial
/// unless the class is interactive.
pub fn settle(class: &SessionClass, verdict: Verdict) -> Verdict {
    match verdict {
        Verdict::Ask(_) if *class != SessionClass::Interactive => {
            Verdict::Deny(NO_ONE_TEXT.to_owned())
        }
        v => v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_core::ApprovalRule;

    // T-PRM-26-1
    #[test]
    fn only_an_interactive_session_asks() {
        let ask = || Verdict::Ask(ApprovalRule::ActsOutward);
        assert_eq!(settle(&SessionClass::Interactive, ask()), ask());
        for class in [SessionClass::Autonomous, SessionClass::Delegated] {
            assert_eq!(settle(&class, ask()), Verdict::Deny(NO_ONE_TEXT.into()));
            assert_eq!(settle(&class, Verdict::Allow), Verdict::Allow);
        }
    }
}
