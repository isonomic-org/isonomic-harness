// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session's status while the app that runs its client calls is
//! gone: `awaiting_client` while a call is open for it, and `active`
//! again as soon as none is (answered, timed out, cancelled, or sealed on
//! load) or the app is back.

use crate::machine::Session;
use crate::*;

impl Session {
    /// Tell the person the app that runs the open client calls is gone.
    pub(crate) fn awaiting(&mut self) {
        let timeout = self.cfg.preset.policy.client_timeout_ms;
        let calls = self.client.gone(&self.app.clone(), self.now, timeout);
        let mut open = self.client.open();
        open.sort();
        if calls.is_empty() && open.is_empty() {
            return;
        }
        let deadline = self.client.next_deadline();
        self.emit(
            None,
            Event::SessionStatus(SessionStatus {
                mode: None,
                status: Status::AwaitingClient,
                reason: Some("The app that runs these tools is not connected.".into()),
                calls: open,
                deadline,
            }),
        );
    }

    pub(crate) fn client_gone(&mut self) {
        if self.client_gone {
            return;
        }
        self.client_gone = true;
        self.awaiting();
    }

    /// The session's own latest status (not a fork's parent's), when it
    /// is awaiting the app.
    fn shown_awaiting(&self) -> Option<&SessionStatus> {
        let mut mine = self.events.iter().rev().filter(|e| e.session == self.id);
        let last = mine.find_map(|e| match &e.event {
            Event::SessionStatus(s) => Some(s),
            _ => None,
        });
        last.filter(|s| s.status == Status::AwaitingClient)
    }

    fn shows_awaiting(&self) -> bool {
        self.shown_awaiting().is_some()
    }

    /// A call left the open client calls (answered, timed out, cancelled,
    /// or sealed when the session was loaded). A session shown awaiting
    /// the app is active again once none is open; while some still are,
    /// its status names those and their next deadline.
    pub(crate) fn settle_awaiting(&mut self) {
        let Some(shown) = self.shown_awaiting() else {
            return;
        };
        let mut open = self.client.open();
        open.sort();
        if !open.is_empty() {
            let deadline = self.client.next_deadline();
            if shown.calls == open && shown.deadline == deadline {
                return;
            }
            let reason = shown.reason.clone();
            let status = SessionStatus {
                mode: None,
                status: Status::AwaitingClient,
                reason,
                calls: open,
                deadline,
            };
            self.emit(None, Event::SessionStatus(status));
            return;
        }
        self.emit(
            None,
            Event::SessionStatus(SessionStatus {
                mode: None,
                status: Status::Active,
                reason: None,
                calls: Vec::new(),
                deadline: None,
            }),
        );
    }

    /// The app is back. Only a session whose latest status is awaiting it
    /// is told it is active again: one that had no call open for the app,
    /// and so wrote nothing when it went, writes nothing now.
    pub(crate) fn client_back(&mut self) {
        if !self.client_gone {
            return;
        }
        self.client_gone = false;
        self.client.back(&self.app.clone());
        // This session's own, not a fork's parent's.
        if !self.shows_awaiting() {
            return;
        }
        self.emit(
            None,
            Event::SessionStatus(SessionStatus {
                mode: None,
                status: Status::Active,
                reason: None,
                calls: Vec::new(),
                deadline: None,
            }),
        );
    }
}
