// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The four kits of this crate as [`Kit`]s, to register with the host:
//! [`FilesKit`](crate::files::FilesKit), [`ShellKit`](crate::shell::ShellKit), [`WebKit`](crate::web::WebKit) and
//! [`BrowserKit`](crate::browser::BrowserKit).

use crate::browser::BrowserKit;
use crate::web::WebKit;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::sync::Arc;

impl Kit for WebKit {
    fn name(&self) -> &'static str {
        "web"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.me().map(|me| me.tools()).unwrap_or_default()
    }

    /// The addresses the person wrote in the session's log are theirs, and
    /// its private results teach their values. A helper's task is not the
    /// person's.
    fn open(&self, session: &SessionId, _: Option<&SessionId>, log: &[SessionEvent]) {
        let helper = log.iter().any(
            |e| matches!(&e.event, Event::SessionStart(s) if s.class == SessionClass::Delegated),
        );
        for e in log {
            if let (Event::User(user), false) = (&e.event, helper) {
                Kit::heard(self, session, &user.content);
            }
            self.private_store().loaded(session, e);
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

    /// A helper session is never offered `page_act`.
    fn tools(&self, _: &AppId, _: &SessionId, class: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.tools_for(*class == SessionClass::Delegated)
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
