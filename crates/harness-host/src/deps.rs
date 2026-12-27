// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`Deps::new`]: the required services, everything optional absent.

use crate::host::Deps;
use crate::traits::*;
use harness_core::Clock;
use harness_log::SessionStore;
use harness_tools::MemoryResults;
use std::sync::Arc;

impl Deps {
    /// The required services; every optional one absent, no kit, an
    /// in-memory store for kept results and for apps' presets. Callers
    /// then set fields by name, so a new field does not break them.
    #[allow(clippy::too_many_arguments, deprecated)]
    pub fn new(
        store: Arc<dyn SessionStore>,
        model: Arc<dyn ModelClient>,
        clients: Arc<dyn ClientToolChannel>,
        scopes: Arc<dyn ScopeResolver>,
        blobs: Arc<dyn BlobStore>,
        spawner: Arc<dyn Spawner>,
        clock: Arc<dyn Clock>,
        executor: Arc<dyn Executor>,
        locale: Arc<dyn Locale>,
    ) -> Self {
        Self {
            store,
            model,
            clients,
            scopes,
            blobs,
            spawner,
            clock,
            executor,
            locale,
            grants: None,
            kits: Vec::new(),
            results: Arc::new(MemoryResults::new()),
            files: None,
            skills: None,
            web: Default::default(),
            presets: Arc::new(crate::presets::MemoryPresets::default()),
            exec: None,
        }
    }
}
