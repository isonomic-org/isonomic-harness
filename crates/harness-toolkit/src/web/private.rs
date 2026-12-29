// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The private values of every session, in one store the web and browser
//! kits share (`docs/kits-web.md`, rule 12.4): the text of a logged result
//! of a call that reads private data teaches its long values, and an
//! address of `read_url`, `save_url` or `page_open` that carries one under
//! a credential name is refused. A call reads private data when its tool
//! declares it (on its `tool.call`) or when its access adds it (a page of
//! a site the person signed in to), which the kit that resolved the call
//! says with [`reads_private`](PrivateStore::reads_private). Memory only.

use super::secret::PrivateValues;
use harness_core::kits::BROWSER_SPECS;
use harness_core::{Block, CallId, Effect, Event, SessionEvent, SessionId};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The most calls waiting for their result, per session; the oldest goes.
const CALLS: usize = 256;

/// What one session has in the store.
#[derive(Default)]
struct Seen {
    values: PrivateValues,
    /// Calls that read private data, whose results are not yet logged.
    calls: Vec<CallId>,
    /// On load: whether the person signed in to a site so far.
    signed: bool,
}

/// The private values of every session. The host gives the web kit's
/// store to the browser kit, so both check against the same values.
#[derive(Default)]
pub struct PrivateStore {
    all: Mutex<BTreeMap<SessionId, Seen>>,
}

impl PrivateStore {
    fn seen<T>(&self, session: &SessionId, f: impl FnOnce(&mut Seen) -> T) -> T {
        let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(session.clone()).or_default())
    }

    /// Work on the values `session` learned.
    pub fn with<T>(&self, session: &SessionId, f: impl FnOnce(&PrivateValues) -> T) -> T {
        self.seen(session, |s| f(&s.values))
    }

    /// Learn the long values of `text`, a private result of `session`.
    pub fn learn(&self, session: &SessionId, text: &str) {
        self.seen(session, |s| s.values.learn(text));
    }

    /// The call's access adds the reads-private effect: its result,
    /// when it is logged, teaches its values.
    pub fn reads_private(&self, session: &SessionId, call: &CallId) {
        self.seen(session, |s| mark(s, call));
    }

    /// An event of `session` was logged: the result of a call that reads
    /// private data teaches its values.
    pub fn logged(&self, session: &SessionId, e: &SessionEvent) {
        self.seen(session, |s| take(s, e, false));
    }

    /// An event of `session` was read back on load. The access of a page
    /// call is not in the log, so every page call after the person signed
    /// in to a site counts as reading private data.
    pub fn loaded(&self, session: &SessionId, e: &SessionEvent) {
        self.seen(session, |s| take(s, e, true));
    }

    /// These sessions were purged: what they learned goes.
    pub fn forget(&self, sessions: &[SessionId]) {
        let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|s, _| !sessions.contains(s));
    }
}

fn mark(s: &mut Seen, call: &CallId) {
    if !s.calls.contains(call) {
        s.calls.push(call.clone());
    }
    let over = s.calls.len().saturating_sub(CALLS);
    s.calls.drain(..over);
}

/// Whether a page tool's access may add the reads-private effect.
fn page_call(tool: &str) -> bool {
    tool != "page_close" && BROWSER_SPECS.iter().any(|k| k.name == tool)
}

fn take(s: &mut Seen, e: &SessionEvent, load: bool) {
    match &e.event {
        Event::BrowserControl(c) if load && !c.on && c.signed_in == Some(true) => {
            s.signed = true;
        }
        Event::ToolCall(c)
            if c.effects.contains(&Effect::ReadsPrivateData)
                || (load && s.signed && page_call(&c.tool)) =>
        {
            mark(s, &c.call);
        }
        Event::ToolResult(r) => {
            if let Some(i) = s.calls.iter().position(|c| *c == r.call) {
                s.calls.remove(i);
                for b in &r.content {
                    if let Block::Text { text } = b {
                        s.values.learn(text);
                    }
                }
            }
        }
        _ => {}
    }
}
