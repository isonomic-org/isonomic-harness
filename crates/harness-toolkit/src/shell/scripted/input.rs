// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted backend's reads, waits, writes and stops over its clock.

use super::steps::Kind;
use super::{lock, unknown, State};
use crate::shell::{Ended, ExecError, ExecResult, Output, Progress, Typed, Typist, Wait};
use harness_core::shell::{errors as code, BURST_MS};
use harness_core::{Millis, SessionId};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

/// A read now: what is new, and the end when it has come.
pub(super) fn read_now(st: &mut State, session: &SessionId, id: &str) -> ExecResult<Progress> {
    st.settle();
    if let Some((ended, output)) = st.gone.remove(&(session.clone(), id.to_owned())) {
        return Ok(Progress {
            output,
            ended: Some(ended),
            waiting: false,
        });
    }
    let (now, exact) = (st.clock, st.knobs.exact_waiting);
    let mut n = st.ends;
    let p = st.proc(session, id).ok_or_else(|| unknown(id))?;
    if let Kind::Stay { later, exit } = &mut p.kind {
        let text = later.pop_front().unwrap_or_default();
        let last = later.is_empty().then_some(*exit).flatten();
        p.wrote(now, &text);
        if let Some(code) = last {
            p.watched += 1;
            p.end(now, Ended::exit(code), &mut n);
            p.watched -= 1;
        }
    }
    p.touched = now;
    let output = p.take();
    let waiting = p.waiting(now, exact);
    let ended = p.ended.clone().map(|(_, e)| e);
    st.ends = n;
    if ended.is_some() {
        let procs = st.procs.entry(session.clone()).or_default();
        procs.retain(|p| p.id != id);
    }
    Ok(Progress {
        output,
        ended,
        waiting,
    })
}

/// A stop: the process and its tree end and are forgotten; a read that
/// waits on it gets the end.
pub(super) fn stop(st: &mut State, session: &SessionId, id: &str) -> ExecResult<Output> {
    st.settle();
    let fails = st.knobs.stop_fails;
    let p = st.proc(session, id).ok_or_else(|| unknown(id))?;
    if fails && p.running() {
        return Err(ExecError::new(
            code::STOP_FAILED,
            format!("{id} did not end within 5 s. It is still listed; the person can end it."),
        ));
    }
    let mut text = match &mut p.kind {
        Kind::Stay { later, .. } => later.pop_front().unwrap_or_default(),
        _ => String::new(),
    };
    let mut output = p.take();
    text.insert_str(0, &output.text);
    output.text = text;
    let watched = p.watched > 0;
    let procs = st.procs.entry(session.clone()).or_default();
    procs.retain(|p| p.id != id);
    st.stops.push((session.clone(), id.to_owned()));
    if watched {
        let key = (session.clone(), id.to_owned());
        st.gone.insert(key, (Ended::signal(), Output::default()));
    }
    st.wake();
    Ok(output)
}

/// Input to a process.
pub(super) fn write(
    st: &mut State,
    session: &SessionId,
    id: &str,
    typed: &Typed,
    by: Typist,
) -> ExecResult<()> {
    st.settle();
    let now = st.clock;
    let mut n = st.ends;
    let p = st.proc(session, id).ok_or_else(|| unknown(id))?;
    if let Some((_, e)) = &p.ended {
        let text = match e.code {
            Some(c) => format!("{id} ended with exit code {c}."),
            None => format!("{id} has ended."),
        };
        return Err(ExecError::new(code::ENDED, text));
    }
    if !p.takes_input {
        return Err(ExecError::new(
            code::NO_INPUT,
            format!("{id} takes no input."),
        ));
    }
    p.touched = now;
    // The model's write is read by its own call: its end is no notice.
    let model = by == Typist::Model;
    p.watched += u32::from(model);
    match typed {
        Typed::Bytes(b) => {
            let text = String::from_utf8_lossy(b).into_owned();
            if p.terminal && model {
                p.wrote(now, &text.replace('\r', "\r\n"));
            }
            if let Kind::Prompt { replies, exit } = &mut p.kind {
                let said = text.trim_end_matches(['\r', '\n']);
                if replies.front().is_some_and(|(want, _)| want == said) {
                    let (_, reply) = replies.pop_front().unwrap_or_default();
                    let last = replies.is_empty().then_some(*exit).flatten();
                    p.wrote(now, &reply);
                    if let Some(c) = last {
                        p.end(now, Ended::exit(c), &mut n);
                    }
                }
            }
        }
        Typed::Interrupt => p.end(now, Ended::signal(), &mut n),
        Typed::EndOfInput => {
            if !p.terminal {
                p.takes_input = false;
            }
            match p.kind {
                Kind::Reads { exit } => p.end(now, Ended::exit(exit), &mut n),
                Kind::Prompt { .. } => p.end(now, Ended::exit(1), &mut n),
                _ => {}
            }
        }
    }
    p.watched -= u32::from(model);
    st.ends = n;
    st.knobs
        .writes
        .push((session.clone(), id.to_owned(), typed.clone(), by));
    st.wake();
    Ok(())
}

/// The raw end of what a process wrote; a peek that `touches` is
/// activity and is recorded, a glance is neither.
pub(super) fn peek(
    st: &mut State,
    session: &SessionId,
    id: &str,
    max: usize,
    touches: bool,
) -> String {
    st.settle();
    if touches {
        st.knobs.peeks.push((session.clone(), id.to_owned()));
    }
    let now = st.clock;
    let Some(p) = st.proc(session, id) else {
        return String::new();
    };
    if touches {
        p.touched = now;
    }
    let mut from = p.tail.len().saturating_sub(max);
    while !p.tail.is_char_boundary(from) {
        from += 1;
    }
    p.tail[from..].to_owned()
}

/// Processes that ended unwatched, each once, in the order they ended.
pub(super) fn take_ended(st: &mut State) -> Vec<(SessionId, String, Ended)> {
    st.settle();
    let mut out: Vec<(u64, SessionId, String, Ended)> = Vec::new();
    for (s, procs) in st.procs.iter_mut() {
        for p in procs.iter_mut() {
            if let (Some(n), Some((_, e))) = (p.unwatched.take(), &p.ended) {
                out.push((n, s.clone(), p.id.clone(), e.clone()));
            }
        }
    }
    out.sort_by_key(|(n, ..)| *n);
    out.into_iter().map(|(_, s, p, e)| (s, p, e)).collect()
}

/// A read that waits ([`crate::shell::ExecBackend::read_within`]). Output
/// counts as read only when it completes.
pub(super) struct Within {
    state: Arc<Mutex<State>>,
    session: SessionId,
    id: String,
    wait: Wait,
    start: Option<(Millis, u64)>,
    first_seen: Option<Millis>,
    counted: bool,
}

impl Within {
    pub(super) fn new(state: Arc<Mutex<State>>, session: &SessionId, id: &str, wait: Wait) -> Self {
        Self {
            state,
            session: session.clone(),
            id: id.to_owned(),
            wait,
            start: None,
            first_seen: None,
            counted: false,
        }
    }

    fn uncount(&mut self, st: &mut State) {
        if std::mem::take(&mut self.counted) {
            if let Some(p) = st.proc(&self.session, &self.id) {
                p.watched = p.watched.saturating_sub(1);
            }
        }
    }

    /// When the read is to return, as far as it is known now; `None`
    /// when it returns now.
    fn until(&mut self, st: &mut State) -> Option<Option<Millis>> {
        let (now, exact, limits) = (st.clock, st.knobs.exact_waiting, st.knobs.limits);
        let (start, heard) = self.start.unwrap_or((now, 0));
        let heard_now = st.heard.get(&self.session).copied().unwrap_or(0);
        let key = (self.session.clone(), self.id.clone());
        if st.gone.contains_key(&key) || heard_now != heard {
            return None;
        }
        let p = st.proc(&self.session, &self.id)?;
        if !self.counted {
            p.watched += 1;
            self.counted = true;
        }
        let stay = matches!(p.kind, Kind::Stay { .. });
        if stay || !p.running() || p.waiting(now, exact) {
            return None;
        }
        let mut at: Vec<Millis> = p.next(&limits).into_iter().collect();
        match self.wait {
            Wait::First(ms) => {
                if !p.unread.is_empty() {
                    let seen = *self.first_seen.get_or_insert(p.last_output);
                    at.push(seen + BURST_MS);
                }
                at.push(start + ms);
            }
            Wait::Settled { quiet_ms, max_ms } => {
                if !p.unread.is_empty() {
                    at.push(p.last_output + quiet_ms);
                }
                at.push(start + max_ms);
            }
        }
        let first = self.first_seen.map(|f| f + BURST_MS);
        let done = match self.wait {
            Wait::First(ms) => first.is_some_and(|t| now >= t) || now >= start + ms,
            Wait::Settled { quiet_ms, max_ms } => {
                (!p.unread.is_empty() && now >= p.last_output + quiet_ms) || now >= start + max_ms
            }
        };
        (!done).then(|| at.into_iter().filter(|t| *t > now).min())
    }
}

impl Future for Within {
    type Output = ExecResult<Progress>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let state = self.state.clone();
        let mut st = lock(&state);
        if self.start.is_none() {
            let heard = st.heard.get(&self.session).copied().unwrap_or(0);
            self.start = Some((st.clock, heard));
        }
        loop {
            st.settle();
            match self.until(&mut st) {
                None => break,
                Some(Some(next)) if !st.knobs.hold => st.clock = next,
                Some(None) if !st.knobs.hold => break,
                Some(_) => {
                    st.wakers.push(cx.waker().clone());
                    return Poll::Pending;
                }
            }
        }
        self.uncount(&mut st);
        let (session, id) = (self.session.clone(), self.id.clone());
        Poll::Ready(read_now(&mut st, &session, &id))
    }
}

impl Drop for Within {
    fn drop(&mut self) {
        let state = self.state.clone();
        let mut st = lock(&state);
        self.uncount(&mut st);
    }
}
