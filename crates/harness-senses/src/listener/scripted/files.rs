// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted listener's file jobs: each waits behind a live capture;
//! at most four wait; held ones wait until they are cancelled.

use super::{wake, Inner, ScriptedListener};
use crate::feed::lock;
use crate::listener::{FileAsk, FileText};
use crate::{SenseError, SenseResult};
use harness_core::future::BoxFuture;
use harness_core::senses::errors;
use harness_core::{CallId, SessionId};
use std::sync::{Arc, Mutex};
use std::task::Poll;

/// The most file jobs that wait at once.
const WAITING_MAX: usize = 4;

impl ScriptedListener {
    /// A file job for `path` answers this.
    pub fn file(&self, path: &str, text: SenseResult<FileText>) {
        lock(&self.inner).files.insert(path.into(), text);
    }

    /// The next `n` file jobs wait until they are cancelled; a job beyond
    /// four waiting is `speech.busy`.
    pub fn file_waiting(&self, n: usize) {
        lock(&self.inner).hold = n;
    }

    /// Every file job asked, in order.
    pub fn files_asked(&self) -> Vec<FileAsk> {
        lock(&self.inner).asked.clone()
    }
}

/// Drop the jobs `which` picks: they end cancelled.
pub(super) fn drop_jobs(inner: &Mutex<Inner>, which: impl Fn(&(SessionId, CallId)) -> bool) {
    let mut inner = lock(inner);
    inner.calls.push("cancel_file");
    inner.waiting.retain(|job| !which(job));
    let wakers = std::mem::take(&mut inner.wakers);
    drop(inner);
    wake(wakers);
}

pub(super) fn transcribe(
    me: Arc<Mutex<Inner>>,
    ask: &FileAsk,
) -> BoxFuture<'_, SenseResult<FileText>> {
    Box::pin(async move {
        let id = (ask.session.clone(), ask.call.clone());
        let held = {
            let mut inner = lock(&me);
            inner.calls.push("transcribe_file");
            inner.asked.push(ask.clone());
            if inner.waiting.len() >= WAITING_MAX {
                let why = "Four transcriptions are already waiting. Try again when one is done.";
                return Err(SenseError::new(errors::SPEECH_BUSY, why));
            }
            inner.waiting.push(id.clone());
            let held = inner.hold > 0;
            inner.hold = inner.hold.saturating_sub(1);
            held
        };
        let done = std::future::poll_fn(|cx| {
            let mut inner = lock(&me);
            if !inner.waiting.contains(&id) {
                return Poll::Ready(false);
            }
            if held || inner.now.is_some() {
                inner.wakers.push(cx.waker().clone());
                return Poll::Pending;
            }
            inner.waiting.retain(|job| *job != id);
            Poll::Ready(true)
        })
        .await;
        if !done {
            let why = "The transcription was cancelled.";
            return Err(SenseError::new(errors::SPEECH_FAILED, why));
        }
        let files = &lock(&me).files;
        files.get(&ask.path).cloned().unwrap_or_else(|| {
            let why = "This is not sound that can be read.";
            Err(SenseError::new(errors::AUDIO_FORMAT, why))
        })
    })
}
