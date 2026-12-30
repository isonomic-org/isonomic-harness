// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fan-out. Persist, then publish: an event reaches subscribers only after
//! the store accepted it. Each subscriber has a bounded live queue; when it
//! fills, the subscriber is marked lagging and reads from the store until it
//! catches up, so the loop never waits for a subscriber. Live deltas go on
//! a separate, smaller, lossy queue. A subscriber that joins while a reply
//! is being written first gets what the open step has written so far
//! (`events/open.rs`), then the live pieces.

mod open;

use crate::exec::lock;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_log::SessionStore;
use harness_loop::{CaptureDelta, ContextReport};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Poll, Waker};

#[derive(Default)]
struct Live {
    events: VecDeque<SessionEvent>,
    /// Live updates, each with the seq of the event it follows.
    deltas: VecDeque<(Seq, Update)>,
    lagging: bool,
    closed: bool,
    waker: Option<Waker>,
}

/// One subscriber's queues.
pub(crate) struct Feed {
    live: Mutex<Live>,
    cap: usize,
    delta_cap: usize,
}

impl Feed {
    fn wake(l: &mut Live) {
        if let Some(w) = l.waker.take() {
            w.wake();
        }
    }
}

/// The subscribers of one session, and the session's last reports.
#[derive(Default)]
pub(crate) struct Hub {
    feeds: Mutex<Vec<Weak<Feed>>>,
    pub(crate) steps: Mutex<VecDeque<harness_loop::StepReport>>,
    pub(crate) context: Mutex<Option<ContextReport>>,
    /// The seq of the last event published.
    last: AtomicU64,
    /// Who waits for an event to be saved.
    waiting: Mutex<Vec<Waker>>,
    /// What the open step has streamed so far.
    open: Mutex<open::OpenStep>,
}

impl Hub {
    pub(crate) fn join(&self, cap: usize) -> Arc<Feed> {
        let feed = Arc::new(Feed {
            live: Mutex::new(Live::default()),
            cap: cap.max(1),
            delta_cap: (cap / 4).max(8),
        });
        // Under the feeds' lock, so no delta is both in what it starts
        // with and published to it. What it starts with is not held to
        // `delta_cap`: one delta per open text, so a handful.
        let mut feeds = lock(&self.feeds);
        lock(&feed.live).deltas.extend(
            lock(&self.open)
                .so_far()
                .map(|d| (d.after_seq, Update::Delta(d.clone()))),
        );
        feeds.push(Arc::downgrade(&feed));
        feed
    }

    /// Done once the event `seq` is saved and published.
    pub(crate) async fn reached(&self, seq: Seq) {
        std::future::poll_fn(|cx| {
            let mut waiting = lock(&self.waiting);
            if self.last.load(SeqCst) >= seq {
                return Poll::Ready(());
            }
            if !waiting.iter().any(|w| w.will_wake(cx.waker())) {
                waiting.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }

    /// Publish a persisted event. Never blocks.
    pub(crate) fn event(&self, e: &SessionEvent) {
        self.last.store(e.seq, SeqCst);
        for w in std::mem::take(&mut *lock(&self.waiting)) {
            w.wake();
        }
        let mut feeds = lock(&self.feeds);
        feeds.retain(|f| f.strong_count() > 0);
        for f in feeds.iter().filter_map(Weak::upgrade) {
            let mut l = lock(&f.live);
            if l.events.len() >= f.cap {
                l.events.clear();
                l.lagging = true;
            } else if !l.lagging {
                l.events.push_back(e.clone());
            }
            Feed::wake(&mut l);
        }
    }

    /// Publish a live delta; dropped when a subscriber's delta queue is full.
    /// A queued delta wakes the subscriber, as a durable event does.
    pub(crate) fn delta(&self, d: &LiveDelta) {
        let feeds = lock(&self.feeds);
        // An activity line stands alone: it is never replayed.
        if d.kind != harness_core::DeltaKind::Activity {
            lock(&self.open).note(d);
        }
        push(&feeds, d.after_seq, &Update::Delta(d.clone()));
    }

    /// Publish live news of a capture, on the queue of the deltas.
    pub(crate) fn capture(&self, d: CaptureDelta) {
        self.live(d.after_seq, &Update::Capture(d));
    }

    /// Publish where a reading aloud is, after the last event.
    pub(crate) fn speech(&self, u: crate::speech::SpeechUpdate) {
        self.live(self.last.load(SeqCst), &Update::Speech(u));
    }

    /// Keep and publish a context report, on the queue of the deltas. It
    /// follows the event `after`, else the last one published.
    pub(crate) fn context(&self, r: ContextReport, after: Option<Seq>) {
        *lock(&self.context) = Some(r.clone());
        let after = after.unwrap_or_else(|| self.last.load(SeqCst));
        self.live(after, &Update::Context(r));
    }

    /// Whether anyone is subscribed: with nobody, no live output is built.
    pub(crate) fn watched(&self) -> bool {
        lock(&self.feeds).iter().any(|f| f.strong_count() > 0)
    }

    /// Publish live output of a command, after the last event published.
    pub(crate) fn output(&self, o: LiveOutput) {
        self.live(self.last.load(SeqCst), &Update::Output(o));
    }

    /// Publish a helper's progress, after the last event published.
    pub(crate) fn child(&self, p: crate::agent_types::ChildProgress) {
        self.live(self.last.load(SeqCst), &Update::ChildProgress(p));
    }

    fn live(&self, after: Seq, update: &Update) {
        push(&lock(&self.feeds), after, update);
    }

    /// Drop what events about to be saved replace. Called before the
    /// append, so a reader that has the events in the log and then
    /// subscribes is never handed the text they replaced.
    pub(crate) fn settle_open(&self, events: &[SessionEvent]) {
        let mut open = lock(&self.open);
        for e in events {
            open.settle(e);
        }
    }

    /// The session failed: no event will replace what its open step had
    /// streamed, so a later subscriber does not get it.
    pub(crate) fn forget_open(&self) {
        lock(&self.open).clear();
    }

    /// The session is gone (purged): subscribers end.
    pub(crate) fn close(&self) {
        self.forget_open();
        for f in lock(&self.feeds).iter().filter_map(Weak::upgrade) {
            let mut l = lock(&f.live);
            l.closed = true;
            Feed::wake(&mut l);
        }
    }
}

/// Queue a live update on every feed with room for it.
fn push(feeds: &[Weak<Feed>], after: Seq, update: &Update) {
    for f in feeds.iter().filter_map(Weak::upgrade) {
        let mut l = lock(&f.live);
        if l.deltas.len() < f.delta_cap {
            l.deltas.push_back((after, update.clone()));
            Feed::wake(&mut l);
        }
    }
}

/// What a subscriber receives next: a durable event or a live update.
// Events are the common case; boxing them would cost every subscriber an
// allocation to save bytes on the rarer deltas.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// A durable event, in `seq` order.
    Event(SessionEvent),
    /// A live delta (lossy; never stored).
    Delta(LiveDelta),
    /// How full the model's context is (lossy, on the deltas' queue; never
    /// stored).
    Context(ContextReport),
    /// Live news of a capture (lossy, on the deltas' queue; never stored).
    Capture(CaptureDelta),
    /// Live output of a running command (lossy, on the deltas' queue;
    /// never stored).
    Output(LiveOutput),
    /// A helper's progress, on its parent's stream (lossy, on the
    /// deltas' queue; never stored).
    ChildProgress(crate::agent_types::ChildProgress),
    /// Where a reading aloud is (lossy, on the deltas' queue; never
    /// stored).
    Speech(crate::speech::SpeechUpdate),
}

/// What the live queues hold for a waiting subscriber.
#[allow(clippy::large_enum_variant)]
enum Ready {
    Live(Update),
    Event(SessionEvent),
    Lagging,
    Closed,
}

/// The front live update, if every event before it has been delivered.
fn due_delta(l: &mut Live, last: Seq) -> Option<Update> {
    if l.deltas.front()?.0 <= last {
        l.deltas.pop_front().map(|(_, u)| u)
    } else {
        None
    }
}

/// A subscription to one session: durable events with `seq` above where it
/// started, with no gaps or duplicates, then live ones; and live deltas.
pub struct Subscription {
    store: Arc<dyn SessionStore>,
    session: SessionId,
    last: Seq,
    buffer: VecDeque<SessionEvent>,
    backfill: bool,
    feed: Arc<Feed>,
}

impl Subscription {
    pub(crate) fn new(
        store: Arc<dyn SessionStore>,
        session: SessionId,
        from: Seq,
        feed: Arc<Feed>,
    ) -> Self {
        Self {
            store,
            session,
            last: from,
            buffer: VecDeque::new(),
            backfill: true,
            feed,
        }
    }

    /// The last seq delivered.
    pub fn last_seq(&self) -> Seq {
        self.last
    }

    /// The next durable event; `None` once the session is purged and every
    /// event is delivered. (Async, so not an `Iterator`.)
    ///
    /// A live delta wakes the task waiting here, though this future stays
    /// pending. It can be dropped between polls without losing an event, so
    /// a waiter may poll it, drop it when pending, and drain `deltas()`.
    /// [`Subscription::next_update`] does that in one call.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> BoxFuture<'_, Option<SessionEvent>> {
        Box::pin(async move {
            match self.advance(false).await {
                Some(Update::Event(e)) => Some(e),
                _ => None,
            }
        })
    }

    /// The next durable event or live update, whichever comes first; `None`
    /// once the session is purged and every event is delivered.
    ///
    /// Durable events keep their order with no gaps or duplicates. Deltas
    /// stay lossy. A delta is delivered after the event its `after_seq`
    /// names and before the next one, so it never follows the `assistant`
    /// event that replaces it. A subscription that starts while a reply is
    /// being written first gets what it has so far, one delta per block.
    /// Safe to drop between polls.
    pub fn next_update(&mut self) -> BoxFuture<'_, Option<Update>> {
        Box::pin(self.advance(true))
    }

    async fn advance(&mut self, deltas: bool) -> Option<Update> {
        loop {
            if deltas {
                if let Some(d) = due_delta(&mut lock(&self.feed.live), self.last) {
                    return Some(d);
                }
            }
            if let Some(e) = self.buffer.pop_front() {
                if e.seq <= self.last {
                    continue;
                }
                if e.seq == self.last + 1 {
                    self.last = e.seq;
                    return Some(Update::Event(e));
                }
                self.buffer.clear();
                self.backfill = true;
            }
            if self.backfill {
                match self.store.read(&self.session, self.last, 256).await {
                    Ok(got) if !got.is_empty() => {
                        self.buffer.extend(got);
                        continue;
                    }
                    _ => self.backfill = false,
                }
            }
            let (feed, last) = (self.feed.clone(), self.last);
            let got = std::future::poll_fn(|cx| {
                let mut l = lock(&feed.live);
                if deltas {
                    if let Some(d) = due_delta(&mut l, last) {
                        return Poll::Ready(Ready::Live(d));
                    }
                }
                if let Some(e) = l.events.pop_front() {
                    return Poll::Ready(Ready::Event(e));
                }
                if l.lagging {
                    l.lagging = false;
                    return Poll::Ready(Ready::Lagging);
                }
                if l.closed {
                    return Poll::Ready(Ready::Closed);
                }
                l.waker = Some(cx.waker().clone());
                Poll::Pending
            })
            .await;
            match got {
                Ready::Live(d) => return Some(d),
                Ready::Event(e) => self.buffer.push_back(e),
                Ready::Lagging => self.backfill = true,
                Ready::Closed => {
                    // Closed: deliver what the store still has, then end.
                    if let Ok(rest) = self.store.read(&self.session, self.last, 256).await {
                        if !rest.is_empty() {
                            self.buffer.extend(rest);
                            continue;
                        }
                    }
                    return None;
                }
            }
        }
    }

    /// Live deltas received so far (lossy; never stored). Other updates
    /// on the same queue are dropped; [`Subscription::next_update`] gives
    /// them.
    pub fn deltas(&mut self) -> Vec<LiveDelta> {
        let mut live = lock(&self.feed.live);
        let deltas = live.deltas.drain(..).filter_map(|(_, u)| match u {
            Update::Delta(d) => Some(d),
            _ => None,
        });
        deltas.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_log::MemoryStore;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Wake};

    struct Count(AtomicUsize);
    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn delta(text: &str) -> LiveDelta {
        LiveDelta {
            session: SessionId::from("ses_0001"),
            turn: TurnId::from("trn_0001"),
            step: StepId::from("stp_0001"),
            after_seq: 0,
            block: 0,
            kind: DeltaKind::Text,
            text: text.into(),
            call: None,
            tool: None,
        }
    }

    fn status(seq: Seq) -> SessionEvent {
        SessionEvent {
            session: SessionId::from("ses_0001"),
            seq,
            at: 0,
            turn: None,
            step: None,
            event: Event::SessionStatus(SessionStatus {
                mode: None,
                status: Status::Active,
                reason: None,
                calls: Vec::new(),
                deadline: None,
            }),
        }
    }

    #[test]
    fn a_stalled_subscriber_never_holds_more_than_its_queue() {
        let hub = Hub::default();
        let feed = hub.join(8);
        for seq in 1..=100 {
            hub.event(&status(seq));
            let l = lock(&feed.live);
            assert!(
                l.events.len() <= 8,
                "{} queued at seq {seq}",
                l.events.len()
            );
        }
        let l = lock(&feed.live);
        assert!(l.lagging);
        assert!(l.events.is_empty());
    }

    #[test]
    fn a_delta_wakes_a_subscriber_waiting_on_next() {
        let hub = Hub::default();
        let store: Arc<dyn SessionStore> = Arc::new(MemoryStore::new());
        let mut sub = Subscription::new(store, SessionId::from("ses_0001"), 0, hub.join(64));
        let count = Arc::new(Count(AtomicUsize::new(0)));
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);

        // Nothing durable yet: the subscriber waits.
        let mut next = sub.next();
        assert!(next.as_mut().poll(&mut cx).is_pending());
        assert_eq!(count.0.load(Ordering::SeqCst), 0);

        // A delta wakes it. There is still no durable event.
        hub.delta(&delta("Hel"));
        assert_eq!(count.0.load(Ordering::SeqCst), 1);
        assert!(next.as_mut().poll(&mut cx).is_pending());
        drop(next);
        assert_eq!(sub.deltas(), [delta("Hel")]);

        // Each later delta wakes it again once it waits again.
        let mut next = sub.next();
        assert!(next.as_mut().poll(&mut cx).is_pending());
        hub.delta(&delta("lo"));
        assert_eq!(count.0.load(Ordering::SeqCst), 2);
        drop(next);
        assert_eq!(sub.deltas(), [delta("lo")]);
    }

    #[test]
    fn a_subscriber_joining_mid_reply_starts_with_its_beginning() {
        let hub = Hub::default();
        let store: Arc<dyn SessionStore> = Arc::new(MemoryStore::new());
        hub.delta(&delta("1, 2, "));
        hub.delta(&delta("3, "));
        let mut sub =
            Subscription::new(store.clone(), SessionId::from("ses_0001"), 0, hub.join(64));
        hub.delta(&delta("4"));
        assert_eq!(sub.deltas(), [delta("1, 2, 3, "), delta("4")]);

        // Once the reply is recorded, a new subscriber reads it from the log.
        let mut end = status(1);
        end.step = Some(StepId::from("stp_0001"));
        end.event = Event::StepEnd(StepEnd {
            outcome: StepOutcome::Complete,
            duration_ms: 0,
            usage: None,
        });
        // Settled before it is saved: a subscriber that joins between the
        // save and the publish reads the reply from the log only.
        hub.settle_open(std::slice::from_ref(&end));
        let mut late = Subscription::new(store, SessionId::from("ses_0001"), 0, hub.join(64));
        hub.event(&end);
        assert!(late.deltas().is_empty());
    }
}
