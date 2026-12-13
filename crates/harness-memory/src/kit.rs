// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`MemoryKit`]: the memory kit for the host, over a [`MemoryStore`]. It
//! offers no tool yet.

use crate::MemoryStore;
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::sync::Arc;

/// The memory kit over the engine's memory store.
pub struct MemoryKit {
    store: Arc<dyn MemoryStore>,
}

impl MemoryKit {
    /// The kit over `store`.
    pub fn new(store: Arc<dyn MemoryStore>) -> Arc<Self> {
        Arc::new(Self { store })
    }

    /// The store.
    pub fn store(&self) -> &Arc<dyn MemoryStore> {
        &self.store
    }
}

impl Kit for MemoryKit {
    fn name(&self) -> &'static str {
        "memory"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        Vec::new()
    }

    /// Memory is not a session's: it outlives a purge of the sessions
    /// that wrote it, and goes only when it is deleted.
    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        ready(Ok(()))
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
