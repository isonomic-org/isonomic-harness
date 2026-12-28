// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The senses as a kit: registered with the host once, like the tool kits.

use crate::capture::Indicator;
use crate::{Listener, TextSink};
use harness_core::future::BoxFuture;
use harness_core::{AppId, SessionClass, SessionId};
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::sync::Arc;

/// What the engine lets the host hear and type with. It has no tools: a
/// person starts a capture, never a model.
pub struct SensesKit {
    listener: Arc<dyn Listener>,
    sink: Option<Arc<dyn TextSink>>,
    indicator: Option<Arc<dyn Indicator>>,
}

impl SensesKit {
    /// A kit over the engine's listener, its sink where it can type into
    /// other apps (without one no dictation starts), and the mark a person
    /// sees while it listens (without one nothing listens).
    pub fn new(
        listener: Arc<dyn Listener>,
        sink: Option<Arc<dyn TextSink>>,
        indicator: Option<Arc<dyn Indicator>>,
    ) -> Arc<Self> {
        Arc::new(SensesKit {
            listener,
            sink,
            indicator,
        })
    }

    /// The mark a person sees while it listens.
    pub fn indicator(&self) -> Option<&Arc<dyn Indicator>> {
        self.indicator.as_ref()
    }

    /// What listens.
    pub fn listener(&self) -> &Arc<dyn Listener> {
        &self.listener
    }

    /// What types.
    pub fn sink(&self) -> Option<&Arc<dyn TextSink>> {
        self.sink.as_ref()
    }
}

impl Kit for SensesKit {
    fn name(&self) -> &'static str {
        "senses"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        Vec::new()
    }

    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.listener.forget(sessions)
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.listener.forget(sessions).await;
            Ok(())
        })
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
