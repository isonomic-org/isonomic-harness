// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`ScriptedSink`]: a fake field, a fake clipboard and a key log. It runs
//! [`ladder`](super::ladder), [`refusal_order`](super::refusal_order),
//! [`paste_wait`](super::paste_wait) and [`key_strokes`](super::key_strokes)
//! itself, with its own [`SinkMemory`](super::SinkMemory), on its own
//! timeline: a paste or paced typing moves the fake's time on, and
//! [`ScriptedSink::advance`] does.

mod field;
mod run;

use super::{AppRef, Attempt, Focus, InsertMethod, Inserted, RefusalFacts, SinkError};
use super::{SinkMemory, SinkResult, Stroke, TextSink};
use field::Field;
use harness_core::future::{ready, BoxFuture};
use harness_core::senses::errors;
use harness_core::SessionId;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};
use std::task::{Poll, Waker};

/// A key event the fake posted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Posted {
    /// Text or a line break (Shift+Return).
    Stroke(Stroke),
    /// The paste chord.
    Paste,
    /// A bare Return: no sink may ever post one. The fake never does; a
    /// bench records it for a sink that did.
    Return,
}

/// What a sink did to the clipboard, by kind and never by content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardWrite {
    /// The transcript, published as a transient entry for a paste.
    Publish,
    /// The person's clipboard given back.
    Restore,
    /// Cleared, because it was empty before the paste.
    Clear,
    /// An ordinary entry, as by [`TextSink::copy`].
    Copy,
}

/// The fake sink for tests. Knobs set the field, the focus, the clipboard
/// and how methods behave; logs say what it did.
pub struct ScriptedSink(Mutex<Inner>);

struct Inner {
    field: Field,
    focus: Focus,
    focus_error: Option<&'static str>,
    moves_at: Vec<(u64, Focus)>,
    move_after: Option<(usize, Focus)>,
    clipboard: Option<String>,
    external: Option<(u64, String)>,
    reads: Vec<u64>,
    force: Option<InsertMethod>,
    outcomes: Vec<(InsertMethod, Attempt)>,
    paced: bool,
    code_app: bool,
    lazy: bool,
    facts: RefusalFacts,
    memory: SinkMemory,
    now: u64,
    inserts: Vec<(SessionId, usize, InsertMethod)>,
    keys: Vec<Posted>,
    writes: Vec<ClipboardWrite>,
    queue: VecDeque<(u64, SessionId)>,
    dropped: Vec<u64>,
    tickets: u64,
    held: bool,
    wakers: Vec<Waker>,
}

/// One insert running and this many waiting; one more is `typing.busy`.
const WAITING: usize = 4;

impl Default for ScriptedSink {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptedSink {
    /// An empty text field in `com.example.editor`, focus id `f1`, every
    /// permission given, a lazy clipboard holding nothing, and the target
    /// reading a paste 40 ms after the chord.
    pub fn new() -> Self {
        let focus = Focus {
            app: AppRef {
                id: "com.example.editor".into(),
                name: "Editor".into(),
            },
            field: Some("text field".into()),
            secure: false,
            protected: false,
            id: "f1".into(),
            before: None,
            after: None,
            selection: false,
        };
        ScriptedSink(Mutex::new(Inner {
            field: Field::default(),
            focus,
            focus_error: None,
            moves_at: Vec::new(),
            move_after: None,
            clipboard: None,
            external: None,
            reads: vec![40],
            force: None,
            outcomes: Vec::new(),
            paced: false,
            code_app: false,
            lazy: true,
            facts: RefusalFacts {
                secure: false,
                protected: false,
                takes_text: true,
                may_read: true,
                may_post: true,
                element_settable: true,
            },
            memory: SinkMemory::default(),
            now: 0,
            inserts: Vec::new(),
            keys: Vec::new(),
            writes: Vec::new(),
            queue: VecDeque::new(),
            dropped: Vec::new(),
            tickets: 0,
            held: false,
            wakers: Vec::new(),
        }))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The focused field's text: `|` is the cursor, `[..]` a selection.
    pub fn field(&self, text: &str) -> &Self {
        self.inner().field = Field::parse(text);
        self
    }

    /// What `focus()` answers; `before`, `after` and `selection` come
    /// from the field.
    pub fn set_focus(&self, focus: Focus) -> &Self {
        self.inner().focus = focus;
        self
    }

    /// `focus()` fails with this code, or answers again with `None`.
    pub fn focus_error(&self, code: Option<&'static str>) -> &Self {
        self.inner().focus_error = code;
        self
    }

    /// The focus changes at `ms` on the fake's timeline.
    pub fn move_focus_at(&self, ms: u64, focus: Focus) -> &Self {
        self.inner().moves_at.push((ms, focus));
        self
    }

    /// The focus changes once `chars` more characters were typed.
    pub fn move_focus_after(&self, chars: usize, focus: Focus) -> &Self {
        self.inner().move_after = Some((chars, focus));
        self
    }

    /// The person's clipboard before a paste.
    pub fn clipboard(&self, text: Option<&str>) -> &Self {
        self.inner().clipboard = text.map(str::to_owned);
        self
    }

    /// Someone else writes the clipboard `ms` after a paste published.
    pub fn external_write(&self, ms: u64, text: &str) -> &Self {
        self.inner().external = Some((ms, text.to_owned()));
        self
    }

    /// When the target reads the published entry, in ms after the paste
    /// chord; empty: it never does.
    pub fn reads_at(&self, ms: &[u64]) -> &Self {
        self.inner().reads = ms.to_vec();
        self
    }

    /// The first method tried.
    pub fn force(&self, method: InsertMethod) -> &Self {
        self.inner().force = Some(method);
        self
    }

    /// What `method` does when tried (default: it works).
    pub fn outcome(&self, method: InsertMethod, attempt: Attempt) -> &Self {
        let mut inner = self.inner();
        inner.outcomes.retain(|(m, _)| *m != method);
        inner.outcomes.push((method, attempt));
        self
    }

    /// Typing one character at a time, as for a remote-desktop client.
    pub fn paced(&self, on: bool) -> &Self {
        self.inner().paced = on;
        self
    }

    /// The app is a code app: no line break goes in.
    pub fn code_app(&self, on: bool) -> &Self {
        self.inner().code_app = on;
        self
    }

    /// The clipboard publishes lazily and reports reads (default true).
    pub fn lazy(&self, on: bool) -> &Self {
        self.inner().lazy = on;
        self
    }

    /// Permissions and field kind; `secure`, `protected` and
    /// `takes_text` are taken from the focus.
    pub fn facts(&self, facts: RefusalFacts) -> &Self {
        self.inner().facts = facts;
        self
    }

    /// Inserts wait while held; the first holds the others behind it.
    pub fn hold(&self, on: bool) -> &Self {
        let mut inner = self.inner();
        inner.held = on;
        inner.wake();
        self
    }

    /// Let time pass on the fake's timeline.
    pub fn advance(&self, ms: u64) -> &Self {
        self.inner().now += ms;
        self
    }

    /// Each insert that reached a field: session, characters and method;
    /// never the text.
    pub fn inserts(&self) -> Vec<(SessionId, usize, InsertMethod)> {
        self.inner().inserts.clone()
    }

    /// Every key event posted.
    pub fn keys(&self) -> Vec<Posted> {
        self.inner().keys.clone()
    }

    /// Every clipboard write, by kind.
    pub fn clipboard_log(&self) -> Vec<ClipboardWrite> {
        self.inner().writes.clone()
    }

    /// The field, marked as for [`ScriptedSink::field`].
    pub fn field_text(&self) -> String {
        self.inner().field.render()
    }

    /// What the clipboard holds now.
    pub fn clipboard_text(&self) -> Option<String> {
        self.inner().clipboard.clone()
    }

    fn poll_insert(
        &self,
        ticket: &mut Option<u64>,
        session: &SessionId,
        text: &str,
        at: &Focus,
        waker: &Waker,
    ) -> Poll<SinkResult<Inserted>> {
        let mut inner = self.inner();
        let me = match *ticket {
            Some(t) => t,
            None if inner.queue.len() > WAITING => {
                let why = "Too many dictations wait to be typed.";
                return Poll::Ready(Err(SinkError::new(errors::TYPING_BUSY, why)));
            }
            None => {
                inner.tickets += 1;
                let t = inner.tickets;
                inner.queue.push_back((t, session.clone()));
                *ticket = Some(t);
                t
            }
        };
        if let Some(i) = inner.dropped.iter().position(|&d| d == me) {
            inner.dropped.remove(i);
            let why = "The session ended before the text was typed.";
            return Poll::Ready(Err(SinkError::new(errors::TYPING_FAILED, why)));
        }
        if inner.held || inner.queue.front().map(|q| q.0) != Some(me) {
            inner.wakers.push(waker.clone());
            return Poll::Pending;
        }
        let result = inner.insert(session, text, at);
        inner.queue.pop_front();
        inner.wake();
        Poll::Ready(result)
    }
}

impl Inner {
    fn wake(&mut self) {
        for w in self.wakers.drain(..) {
            w.wake();
        }
    }

    /// The focus now, after the moves that are due.
    fn current(&mut self) -> Focus {
        let now = self.now;
        if let Some(i) = self.moves_at.iter().rposition(|(at, _)| *at <= now) {
            let moved: Vec<_> = self.moves_at.drain(..=i).collect();
            if let Some((_, f)) = moved.into_iter().last() {
                self.focus = f;
            }
        }
        let mut f = self.focus.clone();
        if !f.secure && f.field.is_some() {
            f.before = self.field.before();
            f.after = self.field.after();
            f.selection = self.field.selection();
        }
        f
    }
}

impl TextSink for ScriptedSink {
    fn focus(&self) -> BoxFuture<'_, SinkResult<Focus>> {
        let mut inner = self.inner();
        if let Some(code) = inner.focus_error {
            return ready(Err(SinkError::new(code, "The focus cannot be read.")));
        }
        ready(Ok(inner.current()))
    }

    fn insert<'a>(
        &'a self,
        session: &'a SessionId,
        text: &'a str,
        at: &'a Focus,
    ) -> BoxFuture<'a, SinkResult<Inserted>> {
        let mut ticket = None;
        Box::pin(std::future::poll_fn(move |cx| {
            self.poll_insert(&mut ticket, session, text, at, cx.waker())
        }))
    }

    fn copy<'a>(&'a self, _session: &'a SessionId, text: &'a str) -> BoxFuture<'a, SinkResult<()>> {
        let mut inner = self.inner();
        inner.clipboard = Some(text.to_owned());
        inner.writes.push(ClipboardWrite::Copy);
        ready(Ok(()))
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        let mut inner = self.inner();
        let waiting: Vec<u64> = inner
            .queue
            .iter()
            .skip(1)
            .filter(|(_, s)| sessions.contains(s))
            .map(|(t, _)| *t)
            .collect();
        inner.queue.retain(|(t, _)| !waiting.contains(t));
        inner.dropped.extend(waiting);
        inner.wake();
        ready(())
    }
}
