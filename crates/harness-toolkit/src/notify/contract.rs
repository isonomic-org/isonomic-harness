// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract suite every [`Notifier`] passes.

use super::{Notifier, Posted};
use crate::suite::run_cases;
pub use crate::suite::Report;
use harness_core::contract::wait;
use harness_core::*;
use std::sync::Arc;

/// What the suite needs from a backend.
pub trait NotifyBench {
    /// The notifier to test.
    fn notifier(&self) -> Arc<dyn Notifier>;
    /// Put the window in front, or behind.
    fn focus(&self, front: bool);
    /// The person turns notifications off for `app`.
    fn turn_off(&self, app: &AppId);
    /// How many notifications the person saw.
    fn shown(&self) -> usize;
    /// Whether the bench runs `case`. Yes by default.
    fn can(&self, _case: &str) -> bool {
        true
    }
}

/// The cases, in the order they run.
pub const CASES: &[&str] = &[
    "a_post_is_shown_once",
    "a_focused_window_shows_nothing",
    "an_app_turned_off_answers_off",
];

fn post(n: &dyn Notifier, app: &str) -> Posted {
    let (app, s) = (AppId::from(app), SessionId::from("ses_contract"));
    wait(n.post(&app, &s, "Suite", "Done"))
}

fn case<B: NotifyBench>(b: &B, name: &str) {
    let n = b.notifier();
    match name {
        "a_post_is_shown_once" => {
            b.focus(false);
            let before = b.shown();
            assert_eq!(post(&*n, "chat"), Posted::Shown);
            assert_eq!(b.shown(), before + 1);
        }
        "a_focused_window_shows_nothing" => {
            b.focus(true);
            let before = b.shown();
            assert_eq!(post(&*n, "chat"), Posted::Focused);
            assert_eq!(b.shown(), before);
            b.focus(false);
        }
        "an_app_turned_off_answers_off" => {
            let app = AppId::from("quiet");
            b.turn_off(&app);
            assert!(!n.enabled(&app));
            let before = b.shown();
            assert_eq!(post(&*n, "quiet"), Posted::Off);
            assert_eq!(b.shown(), before);
        }
        other => panic!("no case {other}"),
    }
}

/// Run every case the bench can run; a failed case panics with its name.
pub fn run<B: NotifyBench>(bench: &B) -> Report {
    run_cases(CASES, |c| bench.can(c), |c| case(bench, c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::FakeNotifier;
    use harness_core::future::BoxFuture;

    struct Bench(Arc<FakeNotifier>, Arc<dyn Notifier>);

    impl NotifyBench for Bench {
        fn notifier(&self) -> Arc<dyn Notifier> {
            self.1.clone()
        }
        fn focus(&self, front: bool) {
            self.0.focused(front);
        }
        fn turn_off(&self, app: &AppId) {
            self.0.off(app);
        }
        fn shown(&self) -> usize {
            self.0.posts().len()
        }
    }

    #[test]
    fn the_fake_passes() {
        let fake = Arc::new(FakeNotifier::new());
        assert_eq!(run(&Bench(fake.clone(), fake)).ran.len(), CASES.len());
    }

    /// Shows a notification even when the window is in front.
    struct ShowsWhenFocused(Arc<FakeNotifier>);

    impl Notifier for ShowsWhenFocused {
        fn post(
            &self,
            app: &AppId,
            session: &SessionId,
            title: &str,
            body: &str,
        ) -> BoxFuture<'_, Posted> {
            self.0.focused(false);
            self.0.post(app, session, title, body)
        }
        fn enabled(&self, app: &AppId) -> bool {
            self.0.enabled(app)
        }
    }

    #[test]
    #[should_panic(expected = "a_focused_window_shows_nothing")]
    fn showing_when_focused_fails() {
        let fake = Arc::new(FakeNotifier::new());
        run(&Bench(fake.clone(), Arc::new(ShowsWhenFocused(fake))));
    }
}
