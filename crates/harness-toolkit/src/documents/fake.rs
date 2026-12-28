// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`FakeDocuments`]: a scripted converter over a file service. It
//! writes the new file through the service under the call's change, so an
//! undo removes it; it writes filler, never a real document.

use super::{Converted, DocError, DocumentConverter};
use crate::files::{ChangeId, FileSystem, Place, WriteOpts};
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::documents_errors as code;
use harness_core::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

/// The largest source the fake converts, as a real one.
const SOURCE_MAX: u64 = 50 << 20;

#[derive(Default)]
struct State {
    sheets: BTreeMap<String, Vec<String>>,
    broken: Vec<String>,
    output: (u64, Option<u32>, Vec<String>),
    unavailable: bool,
    stalls: bool,
    killed: Vec<(SessionId, CallId)>,
    waiting: Vec<Waker>,
    asked: Vec<Option<String>>,
}

/// The scripted converter.
pub struct FakeDocuments {
    fs: Arc<dyn FileSystem>,
    state: Mutex<State>,
}

impl FakeDocuments {
    /// A converter writing through `fs`: 1,024 bytes a file, no page count.
    pub fn new(fs: Arc<dyn FileSystem>) -> Self {
        let state = State {
            output: (1024, None, Vec::new()),
            ..State::default()
        };
        Self {
            fs,
            state: Mutex::new(state),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The workbook at `path` (logical, `Budget/plan.xlsx`) has these
    /// sheets, in order.
    pub fn workbook(&self, path: &str, sheets: &[&str]) {
        let names = sheets.iter().map(|s| (*s).to_owned()).collect();
        self.state().sheets.insert(path.into(), names);
    }

    /// Converting the file at `path` fails.
    pub fn broken(&self, path: &str) {
        self.state().broken.push(path.into());
    }

    /// What a conversion makes.
    pub fn output(&self, bytes: u64, pages: Option<u32>, fonts: &[&str]) {
        let fonts = fonts.iter().map(|f| (*f).to_owned()).collect();
        self.state().output = (bytes, pages, fonts);
    }

    /// The worker is not installed.
    pub fn unavailable(&self) {
        self.state().unavailable = true;
    }

    /// Conversions wait until they are killed.
    pub fn stall(&self) {
        self.state().stalls = true;
    }

    /// The sheet each conversion was asked for, in order.
    pub fn asked(&self) -> Vec<Option<String>> {
        self.state().asked.clone()
    }

    /// The calls killed, in order.
    pub fn killed(&self) -> Vec<CallId> {
        self.state().killed.iter().map(|(_, c)| c.clone()).collect()
    }

    /// Wait for a kill of `by`'s call, when conversions stall.
    async fn stalled(&self, by: &ChangeId) -> bool {
        std::future::poll_fn(|cx| {
            let mut st = self.state();
            if !st.stalls {
                return Poll::Ready(false);
            }
            let mine = (by.session.clone(), by.call.clone());
            if st.killed.contains(&mine) {
                return Poll::Ready(true);
            }
            st.waiting.push(cx.waker().clone());
            Poll::Pending
        })
        .await
    }
}

impl DocumentConverter for FakeDocuments {
    fn available(&self) -> bool {
        !self.state().unavailable
    }

    fn sheets<'a>(&'a self, from: &'a Place) -> BoxFuture<'a, Result<Vec<String>, DocError>> {
        let found = self.state().sheets.get(&from.logical()).cloned();
        ready(Ok(found.unwrap_or_default()))
    }

    fn convert<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        _format: &'a str,
        sheet: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, Result<Converted, DocError>> {
        Box::pin(async move {
            self.state().asked.push(sheet.map(str::to_owned));
            let size = match self.fs.stat(from).await {
                Ok(Some(e)) => e.size,
                Ok(None) => return Err(DocError::new("files.not_found", "no source")),
                Err(e) => return Err(DocError::new(e.code, e.message)),
            };
            if size > SOURCE_MAX {
                return Err(DocError::new(code::TOO_LARGE, "the source is too large"));
            }
            if self.state().broken.contains(&from.logical()) {
                return Err(DocError::new(code::FAILED, "the file is damaged"));
            }
            if self.stalled(by).await {
                return Err(DocError::new(code::TIMEOUT, "stopped"));
            }
            let (bytes, pages, fonts) = self.state().output.clone();
            let filler = "x".repeat(bytes as usize);
            let opts = WriteOpts {
                create: true,
                keep: true,
                ..WriteOpts::default()
            };
            let wrote = self.fs.write_if(to, &filler, &opts, by).await;
            wrote.map_err(|e| DocError::new(e.code, e.message))?;
            Ok(Converted {
                bytes,
                pages,
                fonts_replaced: fonts,
            })
        })
    }

    fn kill(&self, session: &SessionId, call: &CallId) {
        let wakers = {
            let mut st = self.state();
            st.killed.push((session.clone(), call.clone()));
            std::mem::take(&mut st.waiting)
        };
        wakers.into_iter().for_each(Waker::wake);
    }
}
