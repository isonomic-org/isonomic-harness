// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The four kits of this crate as [`Kit`]s, to register with the host:
//! [`FilesKit`], [`ShellKit`](crate::shell::ShellKit), [`WebKit`](crate::web::WebKit) and
//! [`BrowserKit`](crate::browser::BrowserKit).

use crate::browser::BrowserKit;
use crate::files::{files_kit, FileSystem};
use crate::web::WebKit;
use crate::Grants;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::sync::Arc;

/// The files kit over the person's linked folders.
pub struct FilesKit {
    fs: Arc<dyn FileSystem>,
    tools: Vec<Arc<dyn Tool>>,
}

impl FilesKit {
    /// The kit over `fs`.
    pub fn new(fs: Arc<dyn FileSystem>) -> Arc<Self> {
        let tools = files_kit(fs.clone());
        Arc::new(Self { fs, tools })
    }
}

impl Kit for FilesKit {
    fn name(&self) -> &'static str {
        "files"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.tools.clone()
    }

    /// The changes kept to undo go.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let kept = self.fs.forget(sessions).await;
            kept.map_err(|e| format!("{}: {}", e.code, e.message))
        })
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

impl Kit for WebKit {
    fn name(&self) -> &'static str {
        "web"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.me().map(|me| me.tools()).unwrap_or_default()
    }

    /// The addresses the person wrote in the session's log are theirs.
    fn open(&self, session: &SessionId, _: Option<&SessionId>, log: &[SessionEvent]) {
        for e in log {
            if let Event::User(user) = &e.event {
                Kit::heard(self, session, &user.content);
            }
        }
    }

    /// Nothing is stored: what the sessions wrote goes with
    /// [`drop_sessions`](Kit::drop_sessions).
    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        harness_core::future::ready(Ok(()))
    }

    fn drop_sessions(&self, sessions: &[SessionId]) {
        WebKit::forget(self, sessions);
    }

    /// An address in the text the person wrote is theirs to ask for.
    fn heard(&self, session: &SessionId, content: &[Block]) {
        for block in content {
            if let Block::Text { text } = block {
                self.said(session, text);
            }
        }
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

impl Kit for BrowserKit {
    fn name(&self) -> &'static str {
        "browser"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        BrowserKit::tools(self)
    }

    /// Their pages are closed and their profiles destroyed.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            BrowserKit::forget(self, sessions).await;
            Ok(())
        })
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
