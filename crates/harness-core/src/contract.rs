// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What every service contract suite shares: a count of the cases that
//! ran, a rule for skipped cases, and a bounded wait.
//!
//! A suite's `tally` runs each case through [`Tally::case`]; the engine's
//! test of a real backend then calls [`check_tally`] with the suite's case
//! count and the capabilities the backend lacks, so a backend that returns
//! early, or a suite that grew a case its harness does not reach, fails.

use crate::future::BoxFuture;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::task::{Context, Poll, Waker};

/// The most polls [`wait`] gives a future before it fails the case.
pub const POLLS_MAX: usize = 100_000;

/// What a suite run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Cases that ran to their end.
    pub ran: usize,
    /// Cases left out: the case name and the capability it needs.
    pub skipped: Vec<(&'static str, &'static str)>,
}

impl Tally {
    /// An empty tally.
    pub fn new() -> Self {
        Self::default()
    }

    /// Run one case and count it. A panic inside `case` is raised again
    /// with the case name first: `"<name>: <message>"`.
    pub fn case(&mut self, name: &'static str, case: impl FnOnce()) {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(case)) {
            panic!("{name}: {}", message(payload.as_ref()));
        }
        self.ran += 1;
    }

    /// Leave a case out because the backend lacks `capability`.
    pub fn skip(&mut self, name: &'static str, capability: &'static str) {
        self.skipped.push((name, capability));
    }

    /// Add another tally to this one.
    pub fn merge(&mut self, other: Tally) {
        self.ran += other.ran;
        self.skipped.extend(other.skipped);
    }
}

/// The text of a panic payload.
fn message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panicked".to_owned()
    }
}

/// Check a tally against the suite's case count. `absent` lists the
/// capabilities the backend declares it does not have. Errors, first that
/// applies: `"no case ran"`; `"<case> skipped without a capability"`;
/// `"<case> skipped for <capability>, which the backend has"`;
/// `"<ran> ran and <n> skipped of <cases> cases"`.
pub fn check_tally(tally: &Tally, cases: usize, absent: &[&str]) -> Result<(), String> {
    if tally.ran == 0 {
        return Err("no case ran".to_owned());
    }
    if let Some((case, _)) = tally.skipped.iter().find(|(_, c)| c.is_empty()) {
        return Err(format!("{case} skipped without a capability"));
    }
    if let Some((case, cap)) = tally.skipped.iter().find(|(_, c)| !absent.contains(c)) {
        return Err(format!("{case} skipped for {cap}, which the backend has"));
    }
    let skipped = tally.skipped.len();
    if tally.ran + skipped != cases {
        return Err(format!(
            "{} ran and {skipped} skipped of {cases} cases",
            tally.ran
        ));
    }
    Ok(())
}

/// Poll a future to its end without a runtime. Panics with
/// `"did not finish"` after [`POLLS_MAX`] polls.
pub fn wait<T>(mut f: BoxFuture<'_, T>) -> T {
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..POLLS_MAX {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
    panic!("did not finish");
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-EVL-09-3
    #[test]
    fn tally_rejects_unnamed_skip() {
        let tally = Tally {
            ran: 9,
            skipped: vec![("reads_are_capped", "")],
        };
        assert_eq!(
            check_tally(&tally, 10, &[]),
            Err("reads_are_capped skipped without a capability".to_owned())
        );
    }

    #[test]
    fn a_tally_is_checked_in_the_order_of_its_rules() {
        assert_eq!(
            check_tally(&Tally::new(), 3, &[]),
            Err("no case ran".to_owned())
        );
        let mut t = Tally::new();
        t.case("one", || {});
        t.case("two", || {});
        t.skip("three", "links");
        assert_eq!(
            check_tally(&t, 3, &[]),
            Err("three skipped for links, which the backend has".to_owned())
        );
        assert_eq!(check_tally(&t, 3, &["links"]), Ok(()));
        assert_eq!(
            check_tally(&t, 4, &["links"]),
            Err("2 ran and 1 skipped of 4 cases".to_owned())
        );
        let mut more = Tally::new();
        more.case("four", || {});
        t.merge(more);
        assert_eq!(check_tally(&t, 4, &["links"]), Ok(()));
    }

    #[test]
    fn a_failing_case_is_named_and_not_counted() {
        let mut t = Tally::new();
        let caught = catch_unwind(AssertUnwindSafe(|| {
            t.case("reads_are_capped", || panic!("read {} bytes", 9));
        }));
        let payload = caught.unwrap_err();
        assert_eq!(message(payload.as_ref()), "reads_are_capped: read 9 bytes");
        assert_eq!(t.ran, 0);
    }

    #[test]
    fn a_future_that_never_ends_fails_after_the_bound() {
        assert_eq!(wait(crate::future::ready(7)), 7);
        let caught = catch_unwind(|| wait::<()>(Box::pin(std::future::pending())));
        let payload = caught.unwrap_err();
        assert_eq!(message(payload.as_ref()), "did not finish");
    }
}
