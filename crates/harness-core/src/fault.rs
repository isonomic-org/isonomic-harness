// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A plan of faults a test gives to a fake service.
//!
//! A fake or a wrapper calls [`FaultPlan::next`] with the operation's name
//! first: [`Fault::Fail`] returns the service's own failure value,
//! [`Fault::Hang`] returns [`never`], [`Fault::Panic`] panics with
//! `"fault plan: <op>"`, and `None` does the work.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

/// What a fake does instead of its work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Return the fake's failure for this operation.
    Fail,
    /// Never complete.
    Hang,
    /// Panic inside the call.
    Panic,
}

/// One rule: the operation (or `"*"`), the fault, and the uses left
/// (`None`: until cleared).
#[derive(Debug)]
struct Rule {
    op: String,
    fault: Fault,
    left: Option<usize>,
}

#[derive(Debug, Default)]
struct State {
    rules: Vec<Rule>,
    calls: BTreeMap<String, usize>,
    hits: BTreeMap<String, usize>,
}

/// Faults by operation name. `"*"` matches every operation. Rules are
/// tried in the order added; the first with uses left applies.
#[derive(Debug, Default)]
pub struct FaultPlan {
    state: Mutex<State>,
}

impl FaultPlan {
    /// A plan with no fault.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn add(&self, op: &str, fault: Fault, left: Option<usize>) {
        self.lock().rules.push(Rule {
            op: op.to_owned(),
            fault,
            left,
        });
    }

    /// The next `n` calls of `op` fail.
    pub fn fail_n(&self, op: &str, n: usize) {
        self.add(op, Fault::Fail, Some(n));
    }

    /// Every call of `op` fails until [`FaultPlan::clear`].
    pub fn always_fail(&self, op: &str) {
        self.add(op, Fault::Fail, None);
    }

    /// Every call of `op` hangs until [`FaultPlan::clear`].
    pub fn hang(&self, op: &str) {
        self.add(op, Fault::Hang, None);
    }

    /// The next call of `op` panics.
    pub fn panic_once(&self, op: &str) {
        self.add(op, Fault::Panic, Some(1));
    }

    /// Drop every rule; counts stay.
    pub fn clear(&self) {
        self.lock().rules.clear();
    }

    /// What the fake must do for this call of `op`, counting the call.
    pub fn next(&self, op: &str) -> Option<Fault> {
        let mut state = self.lock();
        *state.calls.entry(op.to_owned()).or_default() += 1;
        let rule = state
            .rules
            .iter_mut()
            .find(|r| (r.op == op || r.op == "*") && r.left != Some(0))?;
        if let Some(left) = rule.left.as_mut() {
            *left -= 1;
        }
        let fault = rule.fault;
        *state.hits.entry(op.to_owned()).or_default() += 1;
        Some(fault)
    }

    /// Count a call of `op` that no rule may meet: a wrapper that narrows
    /// its faults (to some batches, say) calls this for the calls outside
    /// them, so [`FaultPlan::calls`] still counts every call.
    pub fn pass(&self, op: &str) {
        *self.lock().calls.entry(op.to_owned()).or_default() += 1;
    }

    /// How many calls of `op` met a fault.
    pub fn hits(&self, op: &str) -> usize {
        self.lock().hits.get(op).copied().unwrap_or(0)
    }

    /// How many calls of `op` were made, with or without a fault.
    pub fn calls(&self, op: &str) -> usize {
        self.lock().calls.get(op).copied().unwrap_or(0)
    }
}

/// A future that never completes, for [`Fault::Hang`].
pub fn never<T: Send + 'static>() -> crate::future::BoxFuture<'static, T> {
    Box::pin(std::future::pending())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_apply_in_order_until_their_uses_run_out() {
        let plan = FaultPlan::new();
        plan.fail_n("read", 2);
        plan.panic_once("*");
        plan.hang("write");
        let got: Vec<_> = (0..4).map(|_| plan.next("read")).collect();
        assert_eq!(
            got,
            [
                Some(Fault::Fail),
                Some(Fault::Fail),
                Some(Fault::Panic),
                None
            ]
        );
        assert_eq!((plan.calls("read"), plan.hits("read")), (4, 3));
        assert_eq!(plan.next("write"), Some(Fault::Hang));
        assert_eq!(plan.next("write"), Some(Fault::Hang));
        plan.clear();
        assert_eq!(plan.next("write"), None);
        assert_eq!((plan.calls("write"), plan.hits("write")), (3, 2));
        plan.always_fail("*");
        assert_eq!(plan.next("stat"), Some(Fault::Fail));
        plan.pass("stat");
        assert_eq!((plan.calls("stat"), plan.hits("stat")), (2, 1));
        assert_eq!((plan.calls("list"), plan.hits("list")), (0, 0));
    }

    #[test]
    fn a_hanging_future_stays_pending() {
        let mut f = never::<u8>();
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(f.as_mut().poll(&mut cx).is_pending());
    }
}
