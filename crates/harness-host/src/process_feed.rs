// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host's side of the shell kit that is not a tool: processes that
//! ended while no call waited on them become notices in their session's
//! loop, live output of commands goes to the session's subscribers at a
//! bounded rate, and a session offered `run_command` is told which shell
//! runs it.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::process::ProcessEnded;
use harness_core::*;
use harness_loop::{Input as LoopInput, Output};
use harness_toolkit::shell::live::Limiter;
use harness_toolkit::shell::{LiveSink, ShellKit};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};

/// The host's live sink: one limiter per waiting call.
#[derive(Default)]
pub(crate) struct Live {
    host: OnceLock<Weak<Inner>>,
    calls: Mutex<BTreeMap<(SessionId, CallId), Call>>,
}

#[derive(Default)]
struct Call {
    process: Option<String>,
    limiter: Limiter,
}

/// A message of one call, ready to publish.
type Message = (SessionId, CallId, Option<String>, (String, bool));

impl Live {
    /// Start: the shell kit's backend sends its output here.
    pub(crate) fn start(me: &Arc<Inner>) {
        if let Some(kit) = me.shell() {
            let _ = me.live.host.set(Arc::downgrade(me));
            kit.watch(Some(me.live.clone()));
        }
    }

    fn host(&self) -> Option<Arc<Inner>> {
        self.host.get().and_then(Weak::upgrade)
    }

    /// Send what is due at `now` (from the host's tick).
    pub(crate) fn flush(&self, now: Millis) {
        let due: Vec<Message> = lock(&self.calls)
            .iter_mut()
            .filter_map(|((s, c), call)| {
                let m = call.limiter.flush(now)?;
                Some((s.clone(), c.clone(), call.process.clone(), m))
            })
            .collect();
        self.publish(due);
    }

    /// The results of these calls were written: what is pending goes out
    /// and their limiters are dropped.
    pub(crate) fn done(&self, session: &SessionId, outs: &[Output]) {
        let mut last = Vec::new();
        for o in outs {
            let Output::Event(SessionEvent {
                event: Event::ToolResult(r),
                ..
            }) = o
            else {
                continue;
            };
            let key = (session.clone(), r.call.clone());
            let Some(mut call) = lock(&self.calls).remove(&key) else {
                continue;
            };
            if let Some(m) = call.limiter.drain() {
                last.push((key.0, key.1, call.process, m));
            }
        }
        self.publish(last);
    }

    fn publish(&self, messages: Vec<Message>) {
        let Some(me) = self.host().filter(|_| !messages.is_empty()) else {
            return;
        };
        for (session, call, process, (text, skipped)) in messages {
            if let Some(slot) = me.slot(&session) {
                slot.hub.output(LiveOutput {
                    session,
                    call,
                    process,
                    text,
                    skipped,
                });
            }
        }
    }
}

impl LiveSink for Live {
    fn output(&self, session: &SessionId, call: &CallId, process: Option<&str>, text: &str) {
        let Some(me) = self.host() else { return };
        // With nobody watching nothing is built.
        if !me.slot(session).is_some_and(|s| s.hub.watched()) {
            return;
        }
        let now = me.now();
        let message = {
            let mut calls = lock(&self.calls);
            let c = calls.entry((session.clone(), call.clone())).or_default();
            if let Some(p) = process {
                c.process = Some(p.to_owned());
            }
            let m = c.limiter.push(now, text);
            m.map(|m| (session.clone(), call.clone(), c.process.clone(), m))
        };
        self.publish(message.into_iter().collect());
    }
}

impl Inner {
    /// The shell kit, when the host has one.
    pub(crate) fn shell(&self) -> Option<&ShellKit> {
        self.kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<ShellKit>())
    }

    /// The line for a session's system text when it is offered
    /// `run_command`.
    pub(crate) fn shell_line(&self, cfg: &harness_loop::Config) -> Option<String> {
        let offered = cfg.tools.iter().any(|t| t.name == "run_command");
        self.shell().filter(|_| offered).map(ShellKit::shell_line)
    }

    /// The person sent a message to the session: its waiting reads end.
    pub(crate) fn shell_heard(&self, session: &SessionId) {
        if let Some(kit) = self.shell() {
            kit.heard(session);
        }
    }

    /// Processes that ended while no call waited on them go to their
    /// sessions' loops as notices; a session that is gone drops them.
    /// Gives the sessions fed.
    pub(crate) fn notices(self: &Arc<Self>) -> Vec<Arc<Slot>> {
        let Some(kit) = self.shell() else {
            return Vec::new();
        };
        let mut fed: Vec<Arc<Slot>> = Vec::new();
        for (session, process, ended) in kit.backend().take_ended() {
            let Some(slot) = self.slot(&session) else {
                continue;
            };
            let notice = Event::ProcessEnded(ProcessEnded {
                process,
                code: ended.code,
                reason: ended.reason,
            });
            self.feed(&slot, LoopInput::Notice(notice));
            if !fed.iter().any(|s| Arc::ptr_eq(s, &slot)) {
                fed.push(slot);
            }
        }
        fed
    }

    /// Notices outside the tick: the sessions fed are written out.
    pub(crate) fn notices_now(self: &Arc<Self>) {
        for s in self.notices() {
            let me = self.clone();
            self.deps
                .spawner
                .spawn(Box::pin(async move { me.flush(&s).await }));
        }
    }
}
