// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`FakeNotifier`]: records what it would show.

use super::{Notifier, Posted};
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use std::sync::{Mutex, MutexGuard};

/// One notification shown: app, session, title, body.
pub type Shown = (AppId, SessionId, String, String);

#[derive(Default)]
struct State {
    focused: bool,
    off: Vec<AppId>,
    posts: Vec<Shown>,
}

/// A notifier whose window is behind others unless told otherwise.
#[derive(Default)]
pub struct FakeNotifier {
    state: Mutex<State>,
}

impl FakeNotifier {
    /// A notifier with every app on and the window behind.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the window is in front.
    pub fn focused(&self, front: bool) {
        self.state().focused = front;
    }

    /// The person turns notifications off for `app`.
    pub fn off(&self, app: &AppId) {
        self.state().off.push(app.clone());
    }

    /// What was shown, in order.
    pub fn posts(&self) -> Vec<Shown> {
        self.state().posts.clone()
    }
}

impl Notifier for FakeNotifier {
    fn post(
        &self,
        app: &AppId,
        session: &SessionId,
        title: &str,
        body: &str,
    ) -> BoxFuture<'_, Posted> {
        let mut st = self.state();
        if st.off.contains(app) {
            return ready(Posted::Off);
        }
        if st.focused {
            return ready(Posted::Focused);
        }
        let shown = (app.clone(), session.clone(), title.into(), body.into());
        st.posts.push(shown);
        ready(Posted::Shown)
    }

    fn enabled(&self, app: &AppId) -> bool {
        !self.state().off.contains(app)
    }
}
