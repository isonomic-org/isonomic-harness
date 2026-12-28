// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pauses, and a screen watch as a capture. A watch starts and ends like
//! any capture, and writes nothing between: its pauses are not events;
//! their sum and the glances the desktop counted go in its `capture.end`.
//! A meeting's pause is written as one `capture.gap {paused}` when it ends
//! (rule AUD-28), and one that reaches its time stops the meeting at its
//! limit. The longest time of either leaves the pauses out.

use super::{Capture, CapturePhase, CaptureStop, State};
use crate::machine::Session;
use crate::{Output, Refusal};
use harness_core::capture::{CaptureKind, GapReason};
use harness_core::{CaptureId, ErrorInfo, Millis};

/// Whether a capture has run its time: `now - started - paused_ms >= max_ms`.
pub fn limit_due(started: Millis, paused_ms: u64, max_ms: u64, now: Millis) -> bool {
    now.saturating_sub(started).saturating_sub(paused_ms) >= max_ms
}

/// A capture's pauses, and the glances of a watch.
#[derive(Debug, Default)]
pub(super) struct Run {
    /// Pauses that ended.
    paused_ms: u64,
    /// The pause now: since, until.
    paused: Option<(Millis, Millis)>,
    /// Glances the desktop counted, known at the end.
    pub(super) glances: u32,
    /// A meeting's pauses that ended, in capture time: from, to.
    spans: Vec<(u64, u64)>,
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

    /// The pause now: since, until.
    pub(super) fn open(&self) -> Option<(Millis, Millis)> {
        self.paused
    }

    /// Whether capture time `at` lies in a meeting's pause: one that ended,
    /// or the one now, which began at capture time `open_from`.
    pub(super) fn holds(&self, at: u64, open_from: Option<u64>) -> bool {
        let closed = self
            .spans
            .iter()
            .any(|(from, to)| (*from..*to).contains(&at));
        closed || open_from.is_some_and(|from| at >= from)
    }

    /// Close a pause whose time has come, or every pause with `force`.
    pub(super) fn settle(&mut self, now: Millis, force: bool) {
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
    limit_due(c.started, c.pause.paused_ms(now), c.limits.max_ms, now)
}

impl Session {
    /// `capture` paused until `until`, or resumed with `None`: a screen
    /// watch or a meeting that listens.
    pub(super) fn pause(&mut self, capture: &CaptureId, until: Option<Millis>) {
        let now = self.now;
        let i = self.captures.iter().position(|c| {
            let pauses = matches!(c.kind, CaptureKind::ScreenWatch | CaptureKind::Meeting);
            c.id == *capture && c.state == State::Listening && pauses
        });
        let Some(i) = i else {
            return self.out.push(Output::Refused(Refusal::NotOpen));
        };
        if self.captures[i].kind == CaptureKind::Meeting {
            return self.pause_meeting(i, until);
        }
        let run = &mut self.captures[i].pause;
        run.settle(now, false);
        match (until, run.paused) {
            (Some(until), Some((since, _))) => run.paused = Some((since, until)),
            (Some(until), None) => run.paused = Some((now, until)),
            (None, _) => run.settle(now, true),
        }
    }

    fn pause_meeting(&mut self, i: usize, until: Option<Millis>) {
        let now = self.now;
        let c = &mut self.captures[i];
        let id = c.id.clone();
        match (until, c.pause.open()) {
            // Paused already: nothing happens.
            (Some(_), Some(_)) => {}
            (Some(_), None) => {
                // A meeting's pause runs to its longest; the time asked
                // is not a meeting's.
                c.pause.paused = Some((now, now + c.limits.pause_max_ms));
                self.clear_partials(i);
                self.mark(i);
                self.phase(id, CapturePhase::Paused);
            }
            (None, Some(_)) => {
                self.unpause(i);
                self.mark(i);
                self.phase(id, CapturePhase::Listening);
            }
            (None, None) => {}
        }
    }

    /// End a meeting's pause, at its time at the latest, and write it.
    pub(super) fn unpause(&mut self, i: usize) {
        let now = self.now;
        let c = &mut self.captures[i];
        let Some((since, until)) = c.pause.open() else {
            return;
        };
        if c.kind == CaptureKind::ScreenWatch {
            return;
        }
        c.pause.settle(now, true);
        let (at_ms, ms) = (c.clock(since), now.min(until).saturating_sub(since));
        // The merger counts it among `gap_ms`.
        c.pause.spans.push((at_ms, at_ms + ms));
        let gaps = c.gaps.push(None, at_ms, ms, GapReason::Paused);
        self.write_gaps(gaps);
    }

    /// A meeting paused for its longest stops at its limit.
    pub(super) fn pause_over(&self, c: &Capture) -> bool {
        let open = c.pause.open().filter(|_| c.kind == CaptureKind::Meeting);
        open.is_some_and(|(_, until)| self.now >= until)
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
            .position(|c| c.id == *capture && c.kind == CaptureKind::ScreenWatch && c.hears());
        let Some(i) = i else {
            return self.out.push(Output::Refused(Refusal::NotOpen));
        };
        let c = &mut self.captures[i];
        let why = match &c.stopped {
            Some((why, _)) => why.clone(),
            None => reason,
        };
        c.pause.settle(now, true);
        c.pause.paused_ms = c.pause.paused_ms.max(paused_ms);
        c.pause.glances = glances;
        self.end(i, why, error);
    }
}
