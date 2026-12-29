// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sites a person signed in to while holding a session's browser,
//! rebuilt from the session's log.

use harness_core::{Event, SessionEvent};
use std::collections::BTreeSet;

/// The sites a session is signed in to: the `site` of every
/// `browser.person_control` hand back that says the person signed in. A
/// site is never removed in a session.
pub fn signed_in(events: &[SessionEvent]) -> BTreeSet<String> {
    events
        .iter()
        .filter_map(|e| match &e.event {
            Event::BrowserControl(c) if !c.on && c.signed_in == Some(true) => c.site.clone(),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_core::BrowserControl;

    fn event(
        seq: u64,
        page: &str,
        on: bool,
        site: Option<&str>,
        signed: Option<bool>,
    ) -> SessionEvent {
        SessionEvent {
            session: "ses_1".into(),
            seq,
            at: 1,
            turn: None,
            step: None,
            event: Event::BrowserControl(BrowserControl {
                page: page.into(),
                on,
                site: site.map(str::to_owned),
                signed_in: signed,
            }),
        }
    }

    // T-WEB-23-1
    #[test]
    fn signed_in_set_is_rebuilt_from_events() {
        let events = [
            event(1, "p1", true, None, None),
            event(2, "p1", false, Some("mail.example"), Some(true)),
            event(3, "p2", true, None, None),
            event(4, "p2", false, Some("news.example"), Some(false)),
        ];
        let set = signed_in(&events);
        assert_eq!(set.into_iter().collect::<Vec<_>>(), ["mail.example"]);
    }
}
