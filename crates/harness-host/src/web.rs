// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web and browser kits in the host (`docs/kits-web.md`): the
//! services the engine may give through the deprecated `Deps.web`, and
//! the names no app's tool may take.

use harness_core::kits::SCREEN_NAMES;
use harness_core::ToolSpec;
use harness_toolkit::browser::Surface;
use harness_toolkit::web::{Egress, SearchProvider};
use std::sync::Arc;

/// The services behind the web and browser kits. Each is optional: a
/// host without one registers none of its tools, so they are never
/// offered.
#[derive(Clone, Default)]
pub struct WebDeps {
    /// Reading pages, for `read_url`; `None` registers no web tool.
    pub egress: Option<Arc<dyn Egress>>,
    /// Web search, for `web_search`; `None` registers no search tool.
    /// Needs `egress`: the web kit is one kit.
    pub search: Option<Arc<dyn SearchProvider>>,
    /// A browser, for the page tools; `None` registers none of them.
    pub surface: Option<Arc<dyn Surface>>,
}

/// The first spec that takes a name kept for computer control, which no
/// app's tool may have.
pub(crate) fn kept_name(specs: &[ToolSpec]) -> Option<&str> {
    let kept = |s: &&ToolSpec| SCREEN_NAMES.contains(&s.name.as_str());
    specs.iter().find(kept).map(|s| s.name.as_str())
}
