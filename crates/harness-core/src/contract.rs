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
use std::cell::Cell;
use std::panic::{self, catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::Duration;

/// How long [`wait`] sleeps, by default, without being woken before it
/// fails the case.
pub const WAIT_MAX: Duration = Duration::from_secs(10);

/// The most times [`wait`] polls a future again because it was woken,
/// so a future that wakes itself forever and never ends fails too.
pub const WAKES_MAX: usize = 10_000_000;

/// The longest [`wait`] sleeps between two polls when nothing wakes it, so
/// a future that returns pending without waking its waker still moves on.
const NAP: Duration = Duration::from_millis(1);

thread_local! {
    /// This thread's bound for [`wait`]; see [`with_wait_limit`].
    static LIMIT: Cell<Duration> = const { Cell::new(WAIT_MAX) };
    /// Where the last panic on this thread was raised.
    static PANICKED_AT: Cell<Option<String>> = const { Cell::new(None) };
}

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
    /// with the case name first and the place it was first raised last:
    /// `"<name>: <message>, at <file>:<line>:<column>"`. A payload that is
    /// not text reads `panicked with a non-text payload`; the case is
    /// always raised again with a `String` payload, so the original
    /// payload cannot be downcast from it. The place is that of the last
    /// panic on this thread inside the case: it is left out when a panic
    /// hook set after the first case replaced the one that records it,
    /// and a case that ends with `resume_unwind`, which skips the hook,
    /// shows the place of an earlier panic it caught, if any.
    pub fn case(&mut self, name: &'static str, case: impl FnOnce()) {
        record_panic_places();
        PANICKED_AT.with(|at| at.set(None));
        if let Err(payload) = catch_unwind(AssertUnwindSafe(case)) {
            let text = message(payload.as_ref());
            match PANICKED_AT.with(Cell::take) {
                Some(at) => panic!("{name}: {text}, at {at}"),
                None => panic!("{name}: {text}"),
            }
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
        "panicked with a non-text payload".to_owned()
    }
}

/// Put a panic hook in front of the current one, once per process, that
/// notes on the panicking thread where the panic was raised and then hands
/// the panic to the hook that was there before.
fn record_panic_places() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let before = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let at = info.location().map(ToString::to_string);
            PANICKED_AT.with(|cell| cell.set(at));
            before(info);
        }));
    });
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

/// Wakes the thread that waits in [`wait`], and notes that it did.
struct Unpark {
    thread: Thread,
    woken: AtomicBool,
}

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.woken.store(true, Ordering::Release);
        self.thread.unpark();
    }
}

/// Poll a future to its end on this thread, without a runtime. Between
/// polls the thread sleeps until the future's waker is woken, from any
/// thread, or for at most a millisecond. Panics with `"did not finish"`
/// once it has slept about this thread's limit without being woken, which is
/// [`WAIT_MAX`] unless [`with_wait_limit`] sets another, or once it has
/// been woken [`WAKES_MAX`] times. Time spent woken is not counted, so a
/// future that a slow host or another thread wakes is waited for.
pub fn wait<T>(mut f: BoxFuture<'_, T>) -> T {
    let limit = LIMIT.with(Cell::get);
    let unpark = Arc::new(Unpark {
        thread: thread::current(),
        woken: AtomicBool::new(false),
    });
    let waker = Waker::from(unpark.clone());
    let mut cx = Context::from_waker(&waker);
    let (mut slept, mut wakes) = (Duration::ZERO, 0_usize);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        if unpark.woken.swap(false, Ordering::Acquire) {
            // The wake also left the thread a park token: take it now, so
            // the next nap is not cut short by a wake already counted. An
            // unpark that lands just after this leaves one token behind,
            // which costs at most one nap: the bound comes early, not late.
            thread::park_timeout(Duration::ZERO);
        } else {
            if slept >= limit {
                panic!("did not finish");
            }
            let nap = NAP.min(limit - slept);
            thread::park_timeout(nap);
            if !unpark.woken.swap(false, Ordering::Acquire) {
                // Counted at full length, so a nap cut short without a
                // wake makes the bound come a little early, never late.
                slept += nap;
                continue;
            }
        }
        wakes += 1;
        if wakes > WAKES_MAX {
            panic!("did not finish");
        }
    }
}

/// Poll `f` while time passes, for at most `within` ms: its answer and the
/// time it took. Between polls `pass` lets `step` ms go by, on the bench's
/// clock, so a suite measures time without reading one.
pub fn drive<T>(
    f: &mut BoxFuture<'_, T>,
    within: u64,
    step: u64,
    mut pass: impl FnMut(u64),
) -> Option<(T, u64)> {
    let mut cx = Context::from_waker(Waker::noop());
    let mut waited = 0;
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return Some((v, waited));
        }
        if waited >= within {
            return None;
        }
        pass(step);
        waited += step;
    }
}

/// Run `body` with [`wait`] bounded by `limit` on this thread, then put the
/// bound back as it was, also when `body` panics.
pub fn with_wait_limit<R>(limit: Duration, body: impl FnOnce() -> R) -> R {
    struct Restore(Duration);
    impl Drop for Restore {
        fn drop(&mut self) {
            LIMIT.with(|l| l.set(self.0));
        }
    }
    let _restore = Restore(LIMIT.with(|l| l.replace(limit)));
    body()
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The text a failing case is raised again with.
    fn raised(name: &'static str, case: impl FnOnce()) -> String {
        let mut t = Tally::new();
        let payload = catch_unwind(AssertUnwindSafe(|| t.case(name, case))).unwrap_err();
        assert_eq!(t.ran, 0, "a failing case is not counted");
        payload
            .downcast::<String>()
            .map(|s| *s)
            .expect("the case is raised again as a String")
    }

    #[test]
    fn a_failing_case_is_named_with_its_message_and_place() {
        let line = Cell::new(0);
        let at = |text: &str| format!("{text}, at {}:{}:", file!(), line.get());
        // A formatted message is a String payload.
        let text = raised("reads_are_capped", || {
            line.set(line!() + 1);
            panic!("read {} bytes", 9)
        });
        assert!(
            text.starts_with(&at("reads_are_capped: read 9 bytes")),
            "{text}"
        );
        // A literal message is a &str payload.
        let text = raised("lists_are_sorted", || {
            line.set(line!() + 1);
            panic!("out of order")
        });
        assert!(
            text.starts_with(&at("lists_are_sorted: out of order")),
            "{text}"
        );
        // Any other payload keeps the name and the place.
        let text = raised("writes_are_atomic", || {
            line.set(line!() + 1);
            panic::panic_any(7_u8)
        });
        let want = at("writes_are_atomic: panicked with a non-text payload");
        assert!(text.starts_with(&want), "{text}");
    }

    #[test]
    fn a_payload_resumed_without_a_hook_keeps_the_name() {
        // `resume_unwind` skips the panic hook, so no place is known.
        let text = raised("links_are_checked", || {
            panic::resume_unwind(Box::new("gone".to_owned()))
        });
        assert_eq!(text, "links_are_checked: gone");
    }

    #[test]
    fn a_future_that_never_ends_fails_after_the_bound() {
        assert_eq!(wait(crate::future::ready(7)), 7);
        let caught = with_wait_limit(Duration::from_millis(20), || {
            catch_unwind(|| wait::<()>(Box::pin(std::future::pending())))
        });
        let payload = caught.unwrap_err();
        assert_eq!(message(payload.as_ref()), "did not finish");
        assert_eq!(LIMIT.with(Cell::get), WAIT_MAX, "the bound is put back");
    }

    #[test]
    fn a_future_that_wakes_itself_forever_fails_after_the_wakes() {
        let caught = catch_unwind(|| {
            wait::<()>(Box::pin(std::future::poll_fn(|cx| {
                cx.waker().wake_by_ref();
                Poll::Pending
            })))
        });
        assert_eq!(message(caught.unwrap_err().as_ref()), "did not finish");
    }
}
