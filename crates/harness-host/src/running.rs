// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The engine tool work a session has running, and how a purge ends it.
//!
//! An engine tool's run, and a kit call's resolve, go through [`work`].
//! A purge stops the session's work and waits until none is left before
//! it deletes anything, so no tool writes for a session after the purge
//! took what the session had. Stopped work is dropped where it waits: it
//! goes no further and nothing of it reaches the loop. Work that would
//! start after the stop does not start.
//!
//! A tool that blocks its thread without waiting cannot be dropped; the
//! purge waits until it returns.

use crate::exec::lock;
use std::future::Future;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

#[derive(Default)]
struct State {
    running: usize,
    stopped: bool,
    /// The tasks whose work is waiting; woken when the work is stopped.
    work: Vec<Waker>,
    /// Who waits for the work to end.
    idle: Vec<Waker>,
}

/// One session's running engine tool work.
#[derive(Default)]
pub(crate) struct Running(Mutex<State>);

/// One piece of work, counted until it is dropped.
struct Counted<'a>(&'a Running);

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        let mut st = lock(&self.0 .0);
        st.running -= 1;
        if st.running == 0 {
            st.work.clear();
            st.idle.drain(..).for_each(Waker::wake);
        }
    }
}

fn keep(wakers: &mut Vec<Waker>, cx: &Context<'_>) {
    if !wakers.iter().any(|w| w.will_wake(cx.waker())) {
        wakers.push(cx.waker().clone());
    }
}

impl Running {
    fn begin(&self) -> Option<Counted<'_>> {
        let mut st = lock(&self.0);
        if st.stopped {
            return None;
        }
        st.running += 1;
        Some(Counted(self))
    }

    /// Whether the work is stopped; if not, `cx` is woken when it is.
    fn stopped(&self, cx: &Context<'_>) -> bool {
        let mut st = lock(&self.0);
        if !st.stopped {
            keep(&mut st.work, cx);
        }
        st.stopped
    }

    /// Stop the work, for good, without waiting for it to end.
    pub(crate) fn halt(&self) {
        let mut st = lock(&self.0);
        st.stopped = true;
        st.work.drain(..).for_each(Waker::wake);
    }

    /// Stop the work, for good, and wait until none is running.
    pub(crate) async fn stop(&self) {
        self.halt();
        std::future::poll_fn(|cx| {
            let mut st = lock(&self.0);
            if st.running == 0 {
                return Poll::Ready(());
            }
            keep(&mut st.idle, cx);
            Poll::Pending
        })
        .await
    }

    /// Run `fut` as a piece of this session's work. `None` when the work
    /// was stopped before `fut` ended, or before it began: `fut` is then
    /// dropped, and has done nothing more.
    pub(crate) async fn work<T>(&self, fut: impl Future<Output = T>) -> Option<T> {
        let _counted = self.begin()?;
        let mut fut = std::pin::pin!(fut);
        std::future::poll_fn(|cx| {
            if self.stopped(cx) {
                return Poll::Ready(None);
            }
            fut.as_mut().poll(cx).map(Some)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::Running;
    use std::future::Future;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};

    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, SeqCst);
        }
    }

    fn waker() -> (Arc<Count>, Waker) {
        let count = Arc::new(Count(AtomicUsize::new(0)));
        (count.clone(), Waker::from(count))
    }

    #[test]
    fn stopped_work_is_dropped_and_the_stop_waits_for_it() {
        let running = Running::default();
        let (work_woken, work_waker) = waker();
        let (stop_woken, stop_waker) = waker();
        // Work that never ends by itself.
        let mut work = std::pin::pin!(running.work(std::future::pending::<()>()));
        let mut cx = Context::from_waker(&work_waker);
        assert!(work.as_mut().poll(&mut cx).is_pending());
        // The stop wakes the work and waits for it.
        let mut stop = std::pin::pin!(running.stop());
        let mut stop_cx = Context::from_waker(&stop_waker);
        assert!(stop.as_mut().poll(&mut stop_cx).is_pending());
        assert_eq!(work_woken.0.load(SeqCst), 1);
        assert_eq!(stop_woken.0.load(SeqCst), 0);
        // The work ends without a result, and the stop is told.
        assert_eq!(work.as_mut().poll(&mut cx), Poll::Ready(None));
        assert_eq!(stop_woken.0.load(SeqCst), 1);
        assert!(stop.as_mut().poll(&mut stop_cx).is_ready());
    }

    #[test]
    fn work_dropped_by_its_task_no_longer_holds_the_stop() {
        let running = Running::default();
        let (_, w) = waker();
        let mut cx = Context::from_waker(&w);
        let mut stop = std::pin::pin!(running.stop());
        {
            let mut work = std::pin::pin!(running.work(std::future::pending::<()>()));
            assert!(work.as_mut().poll(&mut cx).is_pending());
            assert!(stop.as_mut().poll(&mut cx).is_pending());
            // The work is dropped here, at the end of its block.
        }
        assert!(stop.as_mut().poll(&mut cx).is_ready());
    }

    #[test]
    fn no_work_starts_after_the_stop_and_work_before_it_runs() {
        let running = Running::default();
        let (_, w) = waker();
        let mut cx = Context::from_waker(&w);
        let mut done = std::pin::pin!(running.work(async { 7 }));
        assert_eq!(done.as_mut().poll(&mut cx), Poll::Ready(Some(7)));
        assert!(std::pin::pin!(running.stop())
            .as_mut()
            .poll(&mut cx)
            .is_ready());
        let mut late = std::pin::pin!(running.work(async { 7 }));
        assert_eq!(late.as_mut().poll(&mut cx), Poll::Ready(None));
    }
}
