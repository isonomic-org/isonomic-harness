// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`MemoryKit`]: memory for the host: the store, the resolver that turns
//! references into text for the model, and the sensitive-category
//! classifier. The host makes the three memory tools over it, because the
//! host alone decides who may read and change memory; the kit itself
//! offers no tool.

use crate::sensitive::{KeywordClassifier, SensitiveClassifier};
use crate::{MemoryResolver, MemoryStore};
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::sync::Arc;

/// Memory for the host, over the engine's memory store.
pub struct MemoryKit {
    store: Arc<dyn MemoryStore>,
    resolver: Option<Arc<dyn MemoryResolver>>,
    classifier: Arc<dyn SensitiveClassifier>,
}

impl MemoryKit {
    /// The kit over `store`, with no resolver: references reach the model
    /// as they are. The classifier is the keyword list.
    pub fn new(store: Arc<dyn MemoryStore>) -> Arc<Self> {
        Arc::new(Self {
            store,
            resolver: None,
            classifier: Arc::new(KeywordClassifier),
        })
    }

    /// The kit over a store that resolves its own references. The
    /// classifier is the keyword list.
    pub fn over<S: MemoryStore + MemoryResolver + 'static>(store: Arc<S>) -> Arc<Self> {
        Self::with(store.clone(), store, Arc::new(KeywordClassifier))
    }

    /// The kit with each part given: the engine's store, its resolver, and
    /// the classifier it runs on its local model.
    pub fn with(
        store: Arc<dyn MemoryStore>,
        resolver: Arc<dyn MemoryResolver>,
        classifier: Arc<dyn SensitiveClassifier>,
    ) -> Arc<Self> {
        Arc::new(Self {
            store,
            resolver: Some(resolver),
            classifier,
        })
    }

    /// The store.
    pub fn store(&self) -> &Arc<dyn MemoryStore> {
        &self.store
    }

    /// The resolver, when there is one.
    pub fn resolver(&self) -> Option<&Arc<dyn MemoryResolver>> {
        self.resolver.as_ref()
    }

    /// The sensitive-category classifier.
    pub fn classifier(&self) -> &Arc<dyn SensitiveClassifier> {
        &self.classifier
    }
}

impl Kit for MemoryKit {
    fn name(&self) -> &'static str {
        "memory"
    }

    /// None: the host makes the memory tools.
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
