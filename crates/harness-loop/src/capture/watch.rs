// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A screen watch as a capture: it starts and ends like any capture, and
//! writes nothing between. Pauses are not events; their sum and the
//! glances the desktop counted go in its `capture.end`. Its longest time
//! leaves the pauses out.

use super::{Capture, CaptureStop, State};
use crate::machine::Session;
use crate::{Output, Refusal};
use harness_core::{CaptureId, ErrorInfo, Millis};

/// Whether a capture has run its time: `now - started - paused_ms >= max_ms`.
pub fn limit_due(started: Millis, paused_ms: u64, max_ms: u64, now: Millis) -> bool {
    now.saturating_sub(started).saturating_sub(paused_ms) >= max_ms
}

/// What a watch keeps beside a capture's own fields.
#[derive(Debug, Default)]
pub(super) struct Run {
    /// Pauses that ended.
    paused_ms: u64,
    /// The pause now: since, until.
    paused: Option<(Millis, Millis)>,
    /// Glances the desktop counted, known at the end.
    pub(super) glances: u32,
}

impl Run {
    /// All pauses up to `now`, the open one too.
    pub(super) fn paused_ms(&self, now: Millis) -> u64 {
        let open = self
            .paused
            .map_or(0, |(since, until)| now.min(until).saturating_sub(since));
        self.paused_ms + open
    }

    /// When the pause ends, while one runs.
    pub(super) fn paused_until(&self, now: Millis) -> Option<Millis> {
        self.paused.map(|(_, until)| until).filter(|u| *u > now)
    }

    /// Close a pause whose time has come, or every pause with `force`.
    fn settle(&mut self, now: Millis, force: bool) {
        if let Some((since, until)) = self.paused {
            if force || now >= until {
                self.paused_ms += now.min(until).saturating_sub(since);
                self.paused = None;
            }
        }
    }
}

/// Whether a listening capture has run its time.
pub(super) fn over(c: &Capture, now: Millis) -> bool {
    let paused = c.watch.as_ref().map_or(0, |w| w.paused_ms(now));
    limit_due(c.started, paused, c.max_ms, now)
}

impl Session {
    /// The watch of `capture` paused until `until`, or resumed with `None`.
    pub(super) fn pause_watch(&mut self, capture: &CaptureId, until: Option<Millis>) {
        let now = self.now;
        let run = self
            .captures
            .iter_mut()
            .filter(|c| c.id == *capture && c.state == State::Listening)
            .find_map(|c| c.watch.as_mut());
        let Some(run) = run else {
            return self.out.push(Output::Refused(Refusal::NotOpen));
        };
        run.settle(now, false);
        match (until, run.paused) {
            (Some(until), Some((since, _))) => run.paused = Some((since, until)),
            (Some(until), None) => run.paused = Some((now, until)),
            (None, _) => run.settle(now, true),
        }
    }

    /// The desktop ended the watch: write its `capture.end` with what it
    /// counted (the longer of the two sums of pauses). A watch the loop
    /// stopped ends with the stop's reason.
    pub(super) fn watched(
        &mut self,
        capture: &CaptureId,
        reason: CaptureStop,
        (glances, paused_ms): (u32, u64),
        error: Option<ErrorInfo>,
    ) {
        let now = self.now;
        let i = self
            .captures
            .iter()
            .position(|c| c.id == *capture && c.watch.is_some() && c.hears());
        let Some(i) = i else {
            return self.out.push(Output::Refused(Refusal::NotOpen));
        };
        let c = &mut self.captures[i];
        let why = match &c.stopped {
            Some((why, _)) => why.clone(),
            None => reason,
        };
        if let Some(run) = c.watch.as_mut() {
            run.settle(now, true);
            run.paused_ms = run.paused_ms.max(paused_ms);
            run.glances = glances;
        }
        self.end(i, why, error);
    }
}
