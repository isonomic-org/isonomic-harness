// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sessions with no one to ask: an autonomous or delegated session has no
//! person at hand, so a call that would ask is refused instead, and the
//! model is told so in its context.

use crate::Verdict;
use harness_core::access::{reads_only, Access};
use harness_core::kits::agents::errors;
use harness_core::kits::documents::QUIET_CHANGES;
use harness_core::{SessionClass, ToolSpec};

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

/// What a helper is told when its call would have asked the person.
pub const NEEDS_PERSON: &str = "This needs the person. Do not try again; say so in your report.";
/// What the model is told when plan mode refuses a call.
pub const PLAN_READ_ONLY: &str =
    "Plan mode is on: nothing can be changed yet. Finish the plan and call plan.";

/// The verdict for a session of this class. In a class where nobody can be
/// asked (`Delegated`, `Autonomous`), `Ask(_)` becomes a denial: for a
/// helper [`NEEDS_PERSON`], otherwise as [`settle`] says. Every other
/// verdict and every other class pass unchanged.
pub fn for_class(class: &SessionClass, verdict: Verdict) -> Verdict {
    match verdict {
        Verdict::Ask(_) if *class == SessionClass::Delegated => {
            Verdict::Deny(NEEDS_PERSON.to_owned())
        }
        v => settle(class, v),
    }
}

/// The plan mode rule: `Some(Deny(PLAN_READ_ONLY))` when the call is not a
/// read by [`reads_only`] over the narrowed effects, or is one of
/// `QUIET_CHANGES`; otherwise `None` and the usual verdict applies.
pub fn in_plan_mode(spec: &ToolSpec, access: Option<&Access>) -> Option<Verdict> {
    let effects = Access::narrow(access, &spec.effects);
    let quiet = QUIET_CHANGES.contains(&spec.name.as_str());
    let read = !quiet && reads_only(spec.scope.as_ref(), &effects);
    (!read).then(|| Verdict::Deny(PLAN_READ_ONLY.to_owned()))
}

/// The error code a denial text carries: `delegate.needs_person` for
/// [`NEEDS_PERSON`], `plan.read_only` for [`PLAN_READ_ONLY`], else `None`.
pub fn denial_code(reason: &str) -> Option<&'static str> {
    match reason {
        NEEDS_PERSON => Some(errors::NEEDS_PERSON),
        PLAN_READ_ONLY => Some(errors::PLAN_READ_ONLY),
        _ => None,
    }
}

#[cfg(test)]
#[path = "unattended_tests.rs"]
mod class_tests;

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
