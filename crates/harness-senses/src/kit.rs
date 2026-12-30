// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The senses as a kit: registered with the host once, like the tool kits.

use crate::capture::Indicator;
use crate::dictation::sink::TextSink;
use crate::Listener;
use harness_core::future::BoxFuture;
use harness_core::{AppId, SessionClass, SessionId};
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

/// Whether a capture has the microphone, or is about to: from before the
/// listener is asked until the capture's stream is gone. The host's start
/// of a capture and the speech kit's `speak` share it.
#[derive(Clone)]
pub struct Hearing {
    listener: Arc<dyn Listener>,
    taken: Arc<AtomicBool>,
}

impl Hearing {
    /// A capture has the microphone, or is about to.
    pub fn now(&self) -> bool {
        self.taken.load(SeqCst) || self.listener.busy().is_some()
    }

    /// Take the microphone for one capture until the hold is dropped;
    /// `None` while another has it.
    pub fn take(&self) -> Option<HearingHold> {
        let free = !self.taken.swap(true, SeqCst);
        free.then(|| HearingHold(self.taken.clone()))
    }
}

/// The right to listen, given back when dropped.
pub struct HearingHold(Arc<AtomicBool>);

impl Drop for HearingHold {
    fn drop(&mut self) {
        self.0.store(false, SeqCst);
    }
}

/// What the engine lets the host hear and type with. It has no tools: a
/// person starts a capture, never a model.
pub struct SensesKit {
    listener: Arc<dyn Listener>,
    sink: Option<Arc<dyn TextSink>>,
    indicator: Option<Arc<dyn Indicator>>,
    hearing: Hearing,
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
        let hearing = Hearing {
            listener: listener.clone(),
            taken: Arc::default(),
        };
        Arc::new(SensesKit {
            listener,
            sink,
            indicator,
            hearing,
        })
    }

    /// Whether a capture has the microphone.
    pub fn hearing(&self) -> &Hearing {
        &self.hearing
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
