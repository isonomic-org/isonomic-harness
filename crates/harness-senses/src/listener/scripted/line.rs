// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! One scripted capture's stream: what it gives now, and the finals still
//! being decoded after a stop, each given once its work time has passed
//! on the listener's clock.

use super::Inner;
use crate::feed::{lock, Feed, Last};
use crate::listener::{EndReason, Heard};
use crate::transcript::HeardSegment;
use harness_core::future::Stream;
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

impl Last for Heard {
    fn last(&self) -> bool {
        matches!(self, Heard::Ended(_))
    }
}

/// What one capture's stream still has to give.
#[derive(Default)]
pub(super) struct Line {
    pub(super) feed: Feed<Heard>,
    decoding: Mutex<Decoding>,
}

/// Finals heard and not decoded: each with its work time, the clock time
/// the work on the first began, and whether `Ended` follows the last.
#[derive(Default)]
struct Decoding {
    left: VecDeque<(HeardSegment, u64)>,
    since: u64,
    end: bool,
}

impl Line {
    /// Decode `queued` from clock time `now`, one after the other, then end
    /// `Stopped`.
    pub(super) fn drain(&self, queued: Vec<(HeardSegment, u64)>, now: u64) {
        let mut d = lock(&self.decoding);
        d.left = queued.into();
        (d.since, d.end) = (now, true);
        if d.left.is_empty() {
            drop(d);
            self.feed.push([Heard::Ended(EndReason::Stopped)]);
        }
    }

    /// It was stopped, or has ended.
    pub(super) fn stopping(&self) -> bool {
        lock(&self.decoding).end || self.feed.ended()
    }

    /// Nothing more but `end`: what is being decoded is dropped too.
    pub(super) fn cut(&self, end: Heard) {
        let mut d = lock(&self.decoding);
        (d.left, d.end) = (VecDeque::new(), false);
        drop(d);
        self.feed.cut(end);
    }

    /// Give the next decoded final at clock time `now`, if its work is
    /// done; `Ended` goes after the last. Whether one was given.
    fn due(&self, now: u64) -> bool {
        let mut d = lock(&self.decoding);
        match d.left.front() {
            Some((_, work)) if d.since + work <= now => {}
            _ => return false,
        }
        let (segment, work) = d.left.pop_front().expect("a front");
        d.since += work;
        let last = d.left.is_empty() && d.end;
        drop(d);
        let segment = HeardSegment {
            work_ms: u32::try_from(work).unwrap_or(u32::MAX),
            ..segment
        };
        self.feed.push([Heard::Final(segment)]);
        if last {
            self.feed.push([Heard::Ended(EndReason::Stopped)]);
        }
        true
    }
}

/// A capture's stream; it holds the listener until its `Ended` is read or
/// it is dropped.
pub(super) struct Stretch {
    pub(super) line: Arc<Line>,
    pub(super) listener: Arc<Mutex<Inner>>,
}

impl Stretch {
    /// The listener is free for the next capture, and file jobs go on.
    fn free(&self) {
        let mut inner = lock(&self.listener);
        inner.now.take_if(|(_, _, l)| Arc::ptr_eq(l, &self.line));
        let wakers = std::mem::take(&mut inner.wakers);
        drop(inner);
        wakers.into_iter().for_each(|w| w.wake());
    }
}

impl Drop for Stretch {
    fn drop(&mut self) {
        self.free();
    }
}

impl Stream for Stretch {
    type Item = Heard;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Heard>> {
        loop {
            match self.line.feed.poll(cx) {
                Poll::Ready(Some((item, over))) => {
                    if over {
                        self.free();
                    }
                    return Poll::Ready(Some(item));
                }
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => {}
            }
            let now = lock(&self.listener).clock;
            if !self.line.due(now) {
                lock(&self.listener).wakers.push(cx.waker().clone());
                return Poll::Pending;
            }
        }
    }
}
