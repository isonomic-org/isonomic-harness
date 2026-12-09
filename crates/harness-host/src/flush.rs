// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Persist, then publish, and what the host does when that work fails.
//!
//! One flush runs per session at a time. A flush that panics or is dropped
//! gives the session back, so the next one can run. When the store refuses
//! an append, or the flush itself panics, the session's work is stopped,
//! what was not saved is given up, and the loop is rebuilt from the log
//! with its turn sealed as failed: the log stays the truth, and subscribers
//! get `session.status` failed once the store takes it.

use crate::exec::{lock, CatchUnwind};
use crate::host::{Inner, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_log::{SessionMeta, StoreError};
use harness_loop::{Input as LoopInput, Output, Session};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

/// How many times an append the storage could not take is tried.
const APPEND_TRIES: usize = 3;

pub(crate) fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".into())
}

/// The right to flush one session. Dropping it gives the right back, so a
/// flush that panics or is dropped part way never keeps it.
struct Flushing<'a> {
    flag: &'a AtomicBool,
    held: bool,
}

impl<'a> Flushing<'a> {
    fn take(flag: &'a AtomicBool) -> Option<Self> {
        // Built only once the flag is taken: a guard made and dropped on
        // a failed take would let go of another flush's flag.
        (!flag.swap(true, SeqCst)).then(|| Self { flag, held: true })
    }

    fn release(&mut self) {
        self.held = false;
        self.flag.store(false, SeqCst);
    }

    fn retake(&mut self) -> bool {
        self.held = !self.flag.swap(true, SeqCst);
        self.held
    }
}

impl Drop for Flushing<'_> {
    fn drop(&mut self) {
        if self.held {
            self.flag.store(false, SeqCst);
        }
    }
}

impl Inner {
    /// Persist the outbox in order, publishing each event after the store
    /// accepts it, and run side effects after the events before them.
    pub(crate) fn flush<'a>(self: &'a Arc<Self>, slot: &'a Arc<Slot>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let Err(msg) = CatchUnwind(Box::pin(self.drain(slot))).await else {
                return;
            };
            let err = ErrorInfo::new("host.panic", "The session's host work failed.");
            if self.faulted(slot, err, msg).await
                && CatchUnwind(Box::pin(self.drain(slot))).await.is_err()
            {
                lock(&slot.outbox).clear();
            }
        })
    }

    async fn drain(self: &Arc<Self>, slot: &Arc<Slot>) {
        let Some(mut held) = Flushing::take(&slot.flushing) else {
            return;
        };
        'outbox: loop {
            let batch: Vec<Output> = lock(&slot.outbox).drain(..).collect();
            if batch.is_empty() {
                held.release();
                if lock(&slot.outbox).is_empty() || !held.retake() {
                    return;
                }
                continue;
            }
            // A client call is open before its `tool.call` is in the log: an
            // app that reads the log may answer it at once, before the
            // call's own side effect runs below.
            let mut opened: Vec<CallId> = Vec::new();
            if !slot.failed.load(SeqCst) {
                let mut st = lock(&self.state);
                for o in &batch {
                    if let Output::RunTool { call, spec } = o {
                        if spec.kind == ToolKind::Client {
                            st.client_calls.insert((slot.id.clone(), call.call.clone()));
                            opened.push(call.call.clone());
                        }
                    }
                }
            }
            let mut events = Vec::new();
            for o in batch {
                match o {
                    Output::Event(e) => events.push(e),
                    other => {
                        if let Err(e) = self.persist(slot, std::mem::take(&mut events)).await {
                            // Calls whose event was never saved are not open.
                            {
                                let mut st = lock(&self.state);
                                for call in opened.drain(..) {
                                    st.client_calls.remove(&(slot.id.clone(), call));
                                }
                            }
                            self.faulted(slot, unsaved(), e.to_string()).await;
                            continue 'outbox;
                        }
                        if let Output::RunTool { call, .. } = &other {
                            opened.retain(|c| c != &call.call);
                        }
                        self.side_effect(slot, other);
                    }
                }
            }
            if let Err(e) = self.persist(slot, events).await {
                self.faulted(slot, unsaved(), e.to_string()).await;
            }
        }
    }

    async fn persist(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        events: Vec<SessionEvent>,
    ) -> Result<(), StoreError> {
        if events.is_empty() {
            return Ok(());
        }
        let own: Vec<SessionEvent> = events
            .into_iter()
            .filter(|e| e.session == slot.id)
            .collect();
        if slot.purged.load(SeqCst) {
            return Ok(());
        }
        let mut tries = 1;
        while let Err(e) = self.deps.store.append(&slot.id, &own).await {
            // Only the storage's own failure may pass; a refused sequence
            // stays refused.
            if tries == APPEND_TRIES || !matches!(e, StoreError::Backend(_)) {
                return Err(e);
            }
            tries += 1;
        }
        // Purged while the append was on its way: what it wrote goes too,
        // and nobody is told of it. A store that cannot delete it now is
        // no fault of the session's, which is gone: the app's next purge
        // is told of the log that is left.
        if slot.purged.load(SeqCst) {
            let id = std::slice::from_ref(&slot.id);
            if self.deps.store.purge(id).await.is_err() {
                let mut st = lock(&self.state);
                st.unpurged.insert(slot.id.clone(), slot.app.clone());
            }
            return Ok(());
        }
        let mut hits = Vec::new();
        for e in &own {
            slot.hub.event(e);
            if let Some(hit) = self.observe(slot, e) {
                hits.push(hit);
            }
        }
        // The row is not written back for a session purged meanwhile.
        let meta = lock(&slot.meta).clone();
        let _ = self.put_row(slot, &meta).await;
        if let Some(hit) = hits.into_iter().next() {
            self.feed(slot, LoopInput::BudgetStop(hit));
        }
        Ok(())
    }

    /// Write a session's registry row, unless the session is purged. A
    /// row that lands after the purge deleted the session's rows goes
    /// again. False when the session is purged and has no row.
    pub(crate) async fn put_row(
        &self,
        slot: &Slot,
        meta: &SessionMeta,
    ) -> Result<bool, StoreError> {
        if slot.purged.load(SeqCst) {
            return Ok(false);
        }
        self.deps.store.put_meta(meta).await?;
        if !slot.purged.load(SeqCst) {
            return Ok(true);
        }
        let id = std::slice::from_ref(&slot.id);
        self.deps.store.purge(id).await?;
        Ok(false)
    }

    /// Stop what a session has running: its model streams are cancelled
    /// and anything they still deliver is dropped.
    pub(crate) fn stop_work(&self, slot: &Slot) {
        slot.gen.fetch_add(1, SeqCst);
        for (_, token) in std::mem::take(&mut *lock(&slot.tokens)) {
            token.cancel();
        }
    }

    /// The host's own work for a session failed (an append the store
    /// refused, or a panic in a flush). The session is failed, its work is
    /// stopped and what was not saved is given up; then, once per session,
    /// the loop is rebuilt from the log with its turn sealed as failed.
    /// The person reads `err`; `why`, the storage's or the panic's own
    /// words, goes to the audit only. True when there is a rebuilt loop's
    /// output to flush.
    ///
    /// A purged session only stops: it gets no audit record, since its
    /// app's were cleared with it, and no loop from a log that is gone.
    async fn faulted(self: &Arc<Self>, slot: &Arc<Slot>, err: ErrorInfo, why: String) -> bool {
        slot.failed.store(true, SeqCst);
        self.stop_work(slot);
        lock(&slot.outbox).clear();
        let record = AuditRecord {
            session: slot.id.clone(),
            app: slot.app.clone(),
            seq: 0,
            at: self.now(),
            kind: "session.fault".into(),
            call: None,
            detail: format!("{}: {why}", err.code),
        };
        if !self.record_fault(slot, record) {
            return false;
        }
        if slot.resealed.swap(true, SeqCst) {
            return false;
        }
        self.reseal(slot, err).await
    }

    /// Keep a fault's audit record, unless the session is purged. Under
    /// the lock a purge clears the audit with, after it marked the
    /// session: a record is either cleared by the purge or not kept.
    fn record_fault(&self, slot: &Slot, record: AuditRecord) -> bool {
        let mut st = lock(&self.state);
        if slot.purged.load(SeqCst) {
            return false;
        }
        st.audit.push(record);
        true
    }

    /// Replace a session's loop with one rebuilt from the log, its open
    /// turn sealed as failed with `err`. False when the log cannot be
    /// read, or the session is purged.
    async fn reseal(self: &Arc<Self>, slot: &Arc<Slot>, err: ErrorInfo) -> bool {
        if slot.purged.load(SeqCst) {
            return false;
        }
        let meta = lock(&slot.meta).clone();
        let Ok(events) = self.history(&meta).await else {
            return false;
        };
        let (lp, outs) = Session::fail(slot.cfg.clone(), slot.id.clone(), events, self.now(), err);
        // The outputs go in while the loop is held, as in `feed`. What the
        // old loop made after the fault (a rename, a tick) follows events
        // that were never saved, so it goes.
        let mut held = lock(&slot.lp);
        *held = lp;
        let mut outbox = lock(&slot.outbox);
        outbox.clear();
        outbox.extend(outs);
        drop(outbox);
        drop(held);
        true
    }

    /// A loop panicked: rebuild it from the log with its turn sealed as
    /// failed, and mark the session failed. Other sessions never notice.
    pub(crate) fn panicked(self: &Arc<Self>, slot: &Arc<Slot>, msg: String) {
        slot.failed.store(true, SeqCst);
        self.stop_work(slot);
        let me = self.clone();
        let s = slot.clone();
        self.deps.spawner.spawn(Box::pin(async move {
            me.flush(&s).await;
            let err = ErrorInfo::new("loop.panic", format!("The session's loop failed: {msg}"));
            if me.reseal(&s, err).await {
                me.flush(&s).await;
            }
        }));
    }
}

fn unsaved() -> ErrorInfo {
    ErrorInfo::new(
        "store.append",
        "The session could not be saved and was stopped.",
    )
}

/// Whether the loop already holds a result for `call`: looked for from the
/// end of its events back to the call itself.
pub(crate) fn answered(slot: &Slot, call: &CallId) -> bool {
    let lp = lock(&slot.lp);
    for e in lp.events().iter().rev() {
        match &e.event {
            Event::ToolResult(r) if &r.call == call => return true,
            Event::ToolCall(c) if &c.call == call => return false,
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::Flushing;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    #[test]
    fn a_take_that_fails_leaves_the_flag_with_its_holder() {
        let flag = AtomicBool::new(false);
        let held = Flushing::take(&flag).expect("the flag is free");
        assert!(Flushing::take(&flag).is_none());
        assert!(flag.load(SeqCst), "a failed take let go of the flag");
        drop(held);
        assert!(!flag.load(SeqCst));
    }
}
